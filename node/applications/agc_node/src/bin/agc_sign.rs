// Copyright 2026. The AggoraCoin Project
//
// Story 16.7 (DW-707): **`agc_sign`, the one offline tool that signs every authority message** (the logic is `agc_node::authority_sign`; this file is its
// command line). The checkpoint tool `agc_checkpoint` (Story 12.30) stays as it is; this tool covers it too (`agc_sign checkpoint`) and everything else.
//
//   foundation-pay  --network N --seq S --amount A --to-pk <64 hex> --tag <64 hex> --purpose TEXT --expiry-height H [--fee F] --key-file FILE
//   term-seal       --network N --boundary B --revision R --entries CSV --out-dir DIR --key-file FILE      (writes seal.hex and chunk-<i>.hex)
//       (Story 23.4: those two sign HYBRID, with the Foundation's key)
//   award           --network N --terms FILE.json --key-file FILE                  (the city's key, hybrid)
//   cancel          --network N --code <64 hex> --city C --c <64 hex> --key-file FILE                      (the city's key, as above)
//   sync            --network N --c <64 hex> --payee <64 hex> --key-file FILE                              (the key file holds k1's seed)
//   checkpoint      --network N --height H --hash <64 hex> --key-file FILE            (the founder key, hybrid)
//       each signing subcommand also takes [--out FILE] [--json] [--no-policy-check] [--yes], and a Foundation item [--signer-index I] [--partial].
//       Each prints what it is about to sign to stderr, and at a terminal waits for a typed `yes` (`--yes`: does not wait)
//   keygen          --network N --out STORE --pub FILE [--role foundation|founder|city] [--comment TEXT] [--passphrase-fd N] [--i-am-offline-anyway]
//       (Story 23.6: a NEW hybrid key from the operating system's generator, sealed in a version-2 store; prints the public file's line and its fingerprint;
//       refuses while a network interface other than loopback is up. Story 23.6a: --role is required on MainNet and TestNet, sealed and written in the file)
//   fingerprint     --pub FILE       (Story 23.6a: the fingerprint, role and comment of a hybrid public file; no store, no passphrase, no network)
//   city-key-public --network N --key-file FILE [--passphrase-fd N]   (Story 23.3: prints the 128 hex characters of the hybrid public key of a key, a city's,
//                                                        a Foundation signer's or the founder's; opening a store this way re-derives both halves: the store test.
//                                                        Its fingerprint and the store's role go to stderr)
//   key-seal        --network N --out STORE [--seed-fd N | --seed-file FILE (localnet alone)] [--passphrase-fd N]   (Story 18.19: a new sealed store)
//   rekey-make      --network N --city C --new-key <128 hex> --revision R --not-after-epoch E --reason-code X --reason TEXT --out FILE   (unsigned)
//   rekey-sign-foundation  --network N --batch FILE --key-file FILE [--out FILE] [--signer-index I]       (machine A: the Foundation key alone)
//   rekey-sign-founder     --network N --batch FILE --key-file FILE [--out FILE] [--signer-index I]       (machine B: the founder key alone)
//       each rekey signing command also takes [--json] [--no-policy-check]; without --out the batch file is rewritten
//   rekey-combine   FILE FILE... --out FILE [--network N]  both halves, byte-identical bodies, into the item a node takes
//   rekey-verify    --network N @FILE|HEX [--foundation-key <128 hex> ...] [--founder-key <128 hex> ...]  the node's own offline check
//   combine         FILE... [--network N] [--out FILE]   join the partial signatures of ONE payment or seal (same body, no signer twice)
//   verify          --network N @FILE|HEX [--key HEX ...] [--threshold M]   the node's own verifier, and which rule refused (--key: 128 hex, the hybrid key that
//                                                                           judges the item's kind)
//   submit          --grpc ADDR @FILE|HEX                offers the item to a running node (the ONE step that touches a network)
//
// ⭐ Story 6.7a (D-921 item 1): THE CITY-KEY GENERATOR, one tool for TestNet and MainNet (`agc_node::city_ceremony`; `docs/authority-keys.md` §1c):
//   city-seed-make  --network N --first A --count B --out SEEDSTORE [--rehearsal] [--passphrase-fd N] [--i-am-offline-anyway] [--mainnet-ceremony]
//                   (a NEW version-3 seed store: the master from the operating system's generator, sealed with its network, its range of cities and its kind;
//                   prints the path, the network, the range and the seed-id, never the seed)
//   city-table      --network N --seed-store S --out PART [--threads T] [...]       (the PUBLIC keys of the store's range, a part file)
//   city-table-join --network N --part P ... --out TABLE                              (parts that tile 0..28,414 exactly -> the 1,818,496-byte table and its .sha256 line)
//   city-table-check FILE                                                            (public: the node's own parser accepts the table; prints its hash and ok)
//   city-table-verify --network N --seed-store S --table PART-OR-TABLE [...]         (re-derives, compares row by row, names the first row that differs)
//   city-key-public --network N --seed-store S --city I [...]                        (the 128 hex characters of city I's public key; also takes --key-file, below)
//   city-derive     --network N --seed-store S --city I --out KEYSTORE --pub FILE [--comment C] [--table T] [...]   (a version-2 store, role `city`, and its public file)
//       `[...]` is [--passphrase-fd N] [--i-am-offline-anyway] [--mainnet-ceremony]. MainNet commands need --mainnet-ceremony, never run inside a loop or agent
//       session, and (a REAL seed) need a terminal. Every command that opens a seed store refuses one made for another network, or a city outside its range.
//
// ⭐ Stories 18.19 and 23.6 (D-828, D-844): on MainNet and TestNet every `--key-file` is a passphrase-sealed key store (`--passphrase-fd N` or a terminal prompt
// with no echo, never an argument and never an environment variable); a clear file is refused by name before any other input is read. A HYBRID key (a city's,
// the Foundation's, the founder's) is a version-2 store (`keygen`); a sync's `k1` is a version-1 store (`key-seal`), and neither serves for the other. On
// LocalNet alone a hybrid key may also be a file of 160 hex characters, and `k1` an unencrypted OpenSSH Ed25519 private key or 64 hex characters of seed.
// ⛔ It signs offline, over the digest the NODE computes (`tari_core`), builds no preimage, never prints
// or writes the seed, and never writes over the key file. The hex goes to stdout as ONE line (so it pipes into `submit`), and to `--out` if asked; with
// `--json` stdout is one JSON object. Everything else goes to stderr. `docs/authority-keys.md` has the runbook for the real keys.
use std::{
    io::{IsTerminal, Write},
    path::PathBuf,
    process::ExitCode,
};

use agc_node::{
    city_ceremony::{self, Access, CeremonyEnv, Derive, Runtime, SeedMake},
    authority_sign::{
        self as sign, combine, ed25519_public_of, genesis_of, hex_or_file, network_of, read_key, refuse_to_overwrite, refuse_to_overwrite_key, refuse_to_overwrite_store, unhex, verify, verify_rekey,
        CityRekeyBatch, Item, Kind, PaymentSpec, RekeyKey, RekeyRole, RekeySpec, SignContext, Trust,
    },
    checkpoint_tool::parse_key_file,
    key_store::{self, KeyRole, SeedKind},
    keygen::{self, KeygenRequest},
};
use clap::{Args, Parser, Subcommand};
use serde_json::json;

/// What every command that opens or makes a seed store takes (Story 6.7a).
#[derive(Args, Debug, Clone, Copy)]
struct CeremonyFlags {
    /// Read the passphrase from this descriptor (a pipe; with `city-derive`, line 1 opens the seed store and line 2 seals the new key). Without it the terminal
    /// asks, with no echo (twice, for a new passphrase). Refused for a REAL MainNet seed.
    #[clap(long)]
    passphrase_fd: Option<u32>,
    /// Make or open the store although a network interface is up (or the tool cannot tell). Prints a warning. Allowed on TestNet and for a MainNet REHEARSAL store; refused for a REAL MainNet seed.
    #[clap(long)]
    i_am_offline_anyway: bool,
    /// MainNet only: say that this is the MainNet city key ceremony. Without it every MainNet seed command is refused; with it, still never inside a loop or
    /// agent session, and (a REAL seed) only at a terminal.
    #[clap(long)]
    mainnet_ceremony: bool,
}

impl CeremonyFlags {
    fn access(&self) -> Access {
        Access { mainnet_ceremony: self.mainnet_ceremony, passphrase_fd: self.passphrase_fd.is_some(), offline_anyway: self.i_am_offline_anyway }
    }
}

fn note(message: &str) {
    eprintln!("{message}");
}

/// What every ceremony command runs on: the real process's environment and terminals, the real interface list, standard error for notes.
fn ceremony_runtime(env: &CeremonyEnv, threads: Option<usize>) -> Runtime<'_> {
    Runtime {
        env,
        interfaces: std::path::Path::new(keygen::NETWORK_INTERFACES),
        note: &note,
        threads: threads.unwrap_or_else(city_ceremony::default_threads),
    }
}

/// What every signing subcommand takes.
#[derive(Args, Debug)]
struct Common {
    /// The AGC network (localnet, testnet or mainnet): the signature is bound to its genesis block.
    #[clap(long)]
    network: String,
    /// The key. For `sync` (`k1`): a version-1 sealed store (`key-seal`); on LocalNet alone, also an unencrypted OpenSSH Ed25519 private key file, or a file
    /// holding the 32-byte seed as 64 hex characters. For a HYBRID key (`foundation-pay`, `term-seal`, `award`, `cancel` and `checkpoint`): a version-2 sealed
    /// store (`keygen`); on LocalNet alone, also a file of 160 hex characters (the Ed25519 seed, then the 48 bytes of SLH-DSA key generation material).
    #[clap(long)]
    key_file: PathBuf,
    /// Read the store's passphrase from this descriptor: a pipe (a file or a terminal is refused). Without it the terminal asks, with no echo.
    #[clap(long)]
    passphrase_fd: Option<u32>,
    /// Also write the hex to this file (never over the key file).
    #[clap(long)]
    out: Option<PathBuf>,
    /// Print one JSON object instead of the bare hex line.
    #[clap(long)]
    json: bool,
    /// Do not wait for a typed `yes` before signing. What is to be signed is printed all the same. Without this flag the question is asked when standard
    /// input is a terminal.
    #[clap(long)]
    yes: bool,
    /// Do not check the key against the network's own (the Foundation set, the city's table entry, the founder set): for one part of an m-of-n set, or a network
    /// whose keys this build does not carry. Says so on stderr.
    #[clap(long)]
    no_policy_check: bool,
}

/// What a Foundation item adds.
#[derive(Args, Debug)]
struct Foundation {
    /// Which signer of the Foundation's set this key is.
    #[clap(long, default_value_t = 0)]
    signer_index: u32,
    /// Sign ONE part of an m-of-n set (the threshold is not judged); join the parts with `combine`.
    #[clap(long)]
    partial: bool,
}

/// What each half of a re-key takes: the batch file and ONE key. There is no command that takes two.
#[derive(Args, Debug)]
struct RekeyHalf {
    /// The AGC network (localnet, testnet or mainnet): the signature is bound to its genesis block.
    #[clap(long)]
    network: String,
    /// The batch file (`rekey-make` writes it; the other half may already be in it).
    #[clap(long)]
    batch: PathBuf,
    /// THIS role's key (hybrid): a version-2 sealed store; on LocalNet alone also a file of 160 hex characters. One key: a second is refused.
    #[clap(long, required = true)]
    key_file: Vec<PathBuf>,
    /// Read the store's passphrase from this descriptor: a pipe. Without it the terminal asks, with no echo.
    #[clap(long)]
    passphrase_fd: Option<u32>,
    /// Which key of this role's set this is.
    #[clap(long, default_value_t = 0)]
    signer_index: u32,
    /// Write the signed batch to this NEW file instead of back into the batch file. An existing file other than the batch is refused.
    #[clap(long)]
    out: Option<PathBuf>,
    /// Print one JSON object instead of the bare hex line.
    #[clap(long)]
    json: bool,
    /// Do not check the key against the network's set for this role. A key of the other role is still refused. Says so on stderr.
    #[clap(long)]
    no_policy_check: bool,
}

#[derive(Parser, Debug)]
#[clap(about = "Sign, join, check and submit every authority message of AGC (Story 16.7)")]
struct Cli {
    #[clap(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Sign a Foundation payment.
    FoundationPay {
        #[clap(flatten)]
        common: Common,
        #[clap(flatten)]
        foundation: Foundation,
        #[clap(long)]
        seq: u64,
        /// In base units (1 AGC = 1,000,000,000).
        #[clap(long)]
        amount: u64,
        /// The recipient's note key, 64 hex characters.
        #[clap(long)]
        to_pk: String,
        /// The recipient's tag field, 64 hex characters (default: 32 zero bytes).
        #[clap(long)]
        tag: Option<String>,
        /// What the payment is for: the WORK, never a person (D-68).
        #[clap(long)]
        purpose: String,
        /// The block height at or past which the payment is refused.
        #[clap(long)]
        expiry_height: u64,
        /// Default: the floor for `--threshold` signatures.
        #[clap(long)]
        fee: Option<u64>,
        /// How many signatures the fee floor is counted for (default: the network's Foundation set's threshold).
        #[clap(long)]
        threshold: Option<u32>,
    },
    /// Build a Foundation term decision from a CSV and sign its seal; writes `seal.hex` and `chunk-<i>.hex` to `--out-dir`.
    TermSeal {
        #[clap(flatten)]
        common: Common,
        #[clap(flatten)]
        foundation: Foundation,
        #[clap(long)]
        boundary: u32,
        #[clap(long)]
        revision: u32,
        /// One entry a line: `rate,<city>,<annual amount>`, `add,<city>,<zone>,<annual amount>,<key hex 128>`, `remove,<city>,<reason code>,<public reason>`.
        #[clap(long)]
        entries: PathBuf,
        #[clap(long)]
        out_dir: PathBuf,
    },
    /// Sign a city's award with the city's key.
    Award {
        #[clap(flatten)]
        common: Common,
        /// JSON: code, city, total, schedule, commitment, expiry_epoch (the file `agc_pay award` writes has them).
        #[clap(long)]
        terms: PathBuf,
    },
    /// Sign a city's cancellation with the city's key.
    Cancel {
        #[clap(flatten)]
        common: Common,
        #[clap(long)]
        code: String,
        #[clap(long)]
        city: u32,
        /// The award's `C`, 64 hex characters.
        #[clap(long)]
        c: String,
    },
    /// Sign the first sync of an award with its chain key `k1` (the key file holds the 32-byte seed).
    Sync {
        #[clap(flatten)]
        common: Common,
        #[clap(long)]
        c: String,
        #[clap(long)]
        payee: String,
    },
    /// Sign a founder checkpoint.
    Checkpoint {
        #[clap(flatten)]
        common: Common,
        #[clap(long)]
        height: u64,
        #[clap(long)]
        hash: String,
    },
    /// Story 23.6 (D-844): make a NEW hybrid key, offline: seals it into a version-2 store and writes its public file. No existing file is written over.
    Keygen {
        #[clap(long)]
        network: String,
        /// The sealed store to create (mode 0600; it must not exist).
        #[clap(long)]
        out: PathBuf,
        /// The public file to create (it must not exist): one line, `agc-hybrid-v1 <ed25519 hex> <slh-dsa hex> <role> <comment>`.
        #[clap(long = "pub")]
        public_file: PathBuf,
        /// What the key is for: foundation, founder or city. Required on MainNet and TestNet; on LocalNet it may be left out (`unnamed`).
        #[clap(long)]
        role: Option<String>,
        /// The public file's comment (printable ASCII; default: the network's name).
        #[clap(long)]
        comment: Option<String>,
        /// Read the new passphrase from this descriptor (a pipe). Without it the terminal asks twice, with no echo.
        #[clap(long)]
        passphrase_fd: Option<u32>,
        /// Make the key although a network interface is up (or the tool cannot tell). Prints a warning.
        #[clap(long)]
        i_am_offline_anyway: bool,
    },
    /// Story 23.3 (D-844): print the hybrid public key (64 bytes, 128 hex characters: the Ed25519 half, then the SLH-DSA half) of a hybrid key. It is what
    /// `rekey-make --new-key` takes, and (Story 23.4) what `verify --key` and `rekey-verify --foundation-key` take for a Foundation key, and (Story 23.5)
    /// `--founder-key` for the founder's. Its fingerprint and the store's role go to stderr. ⭐ Story 6.7a: with `--seed-store` and `--city` instead of `--key-file`,
    /// the public key of that city as the city-key seed derives it.
    CityKeyPublic {
        #[clap(long)]
        network: String,
        /// A version-2 sealed store; on LocalNet alone also a file of 160 hex characters.
        #[clap(long, conflicts_with_all = ["seed_store", "city"], required_unless_present = "seed_store")]
        key_file: Option<PathBuf>,
        /// A version-3 seed store (Story 6.7a).
        #[clap(long, requires = "city")]
        seed_store: Option<PathBuf>,
        /// With `--seed-store`: the city.
        #[clap(long, requires = "seed_store")]
        city: Option<u32>,
        #[clap(flatten)]
        ceremony: CeremonyFlags,
    },
    /// Story 23.6a: print the fingerprint, role and comment of a hybrid public file. It needs no store, no passphrase and no network.
    Fingerprint {
        /// The `agc-hybrid-v1` public file.
        #[clap(long = "pub")]
        public_file: PathBuf,
    },
    /// Seal a seed into a NEW passphrase-protected key store. No clear file is written, and no existing file is written over.
    KeySeal {
        #[clap(long)]
        network: String,
        /// The store to create (mode 0600; it must not exist).
        #[clap(long)]
        out: PathBuf,
        /// Read the seed from this descriptor, a pipe (a file or a terminal is refused; what feeds the pipe the tool cannot know): 64 hex characters on one line, or an unencrypted OpenSSH private key. Without
        /// this or `--seed-file` the terminal asks for the 64 hex characters, with no echo.
        #[clap(long, conflicts_with = "seed_file")]
        seed_fd: Option<u32>,
        /// LocalNet alone: read the seed from a clear key file. Refused on MainNet and TestNet.
        #[clap(long)]
        seed_file: Option<PathBuf>,
        /// Read the new passphrase from this descriptor (a pipe). Without it the terminal asks twice, with no echo.
        #[clap(long)]
        passphrase_fd: Option<u32>,
    },
    /// Story 6.7a (D-921): make a NEW city-key seed store, offline: the master from the operating system's generator, sealed (version 3) with its network, its range of
    /// cities and its kind. Nothing is written over an existing file; no seed and no passphrase is printed.
    CitySeedMake {
        #[clap(long)]
        network: String,
        /// The first city of the range.
        #[clap(long)]
        first: u32,
        /// How many cities: TestNet's whole roster is `--first 0 --count 28414`.
        #[clap(long)]
        count: u32,
        /// The seed store to create (mode 0600; it must not exist).
        #[clap(long)]
        out: PathBuf,
        /// A REHEARSAL seed: everything made from it has a `.rehearsal` name and never lands in Resources/ or Public_keys/.
        #[clap(long)]
        rehearsal: bool,
        #[clap(flatten)]
        ceremony: CeremonyFlags,
    },
    /// Story 6.7a: the PUBLIC keys of a seed store's range, a part file. The range is the store's.
    CityTable {
        #[clap(long)]
        network: String,
        #[clap(long)]
        seed_store: PathBuf,
        /// The part file to create (it must not exist).
        #[clap(long)]
        out: PathBuf,
        /// Threads that split the cities (default: every core). The result is the same on any number.
        #[clap(long)]
        threads: Option<usize>,
        #[clap(flatten)]
        ceremony: CeremonyFlags,
    },
    /// Story 6.7a: join part files that tile the roster exactly into the table (1,818,496 bytes) and its `.sha256` line. Public: no seed, no passphrase.
    CityTableJoin {
        #[clap(long)]
        network: String,
        /// A part file (repeat it).
        #[clap(long = "part", required = true)]
        parts: Vec<PathBuf>,
        /// The table to create (it must not exist; its `.sha256` line goes beside it).
        #[clap(long)]
        out: PathBuf,
    },
    /// Story 6.7a: check a joined table with the node's own parser and print its hash. Public: no seed, no passphrase.
    CityTableCheck {
        file: PathBuf,
    },
    /// Story 6.7a: re-derive a part file's rows (or a joined table's rows in the store's range) from the seed store and compare them, naming the first row that differs.
    CityTableVerify {
        #[clap(long)]
        network: String,
        #[clap(long)]
        seed_store: PathBuf,
        /// A part file or a joined table.
        #[clap(long)]
        table: PathBuf,
        #[clap(long)]
        threads: Option<usize>,
        #[clap(flatten)]
        ceremony: CeremonyFlags,
    },
    /// Story 6.7a: hand a city its key: derive it from the seed store, seal it in a version-2 store (role `city`) under a NEW passphrase, and write its public file.
    CityDerive {
        #[clap(long)]
        network: String,
        #[clap(long)]
        seed_store: PathBuf,
        #[clap(long)]
        city: u32,
        /// The city's key store to create (mode 0600; it must not exist).
        #[clap(long)]
        out: PathBuf,
        /// The city's public file to create (it must not exist).
        #[clap(long = "pub")]
        public_file: PathBuf,
        /// The public file's comment (printable ASCII; default: the network and the city).
        #[clap(long)]
        comment: Option<String>,
        /// Check the derived public key against this joined table (or part): it must be the table's row.
        #[clap(long)]
        table: Option<PathBuf>,
        #[clap(flatten)]
        ceremony: CeremonyFlags,
    },
    /// Write ONE unsigned re-key batch: the body both halves read and sign.
    RekeyMake {
        #[clap(long)]
        network: String,
        #[clap(long)]
        city: u32,
        /// The city's replacement hybrid public key, 128 hex characters (`city-key-public` prints it).
        #[clap(long)]
        new_key: String,
        /// The city's latest revision + 1 (the first re-key is 1).
        #[clap(long)]
        revision: u32,
        /// The last epoch the batch may be mined in (set it to the current epoch + 1).
        #[clap(long)]
        not_after_epoch: u32,
        #[clap(long)]
        reason_code: u16,
        /// The PUBLIC reason.
        #[clap(long)]
        reason: String,
        /// The batch file to create (it must not exist).
        #[clap(long)]
        out: PathBuf,
    },
    /// Sign the Foundation half of a batch, with the Foundation key alone.
    RekeySignFoundation {
        #[clap(flatten)]
        half: RekeyHalf,
    },
    /// Sign the founder half of a batch, with the founder checkpoint key alone.
    RekeySignFounder {
        #[clap(flatten)]
        half: RekeyHalf,
    },
    /// Join the two signed copies of ONE batch into the item a node takes.
    RekeyCombine {
        /// The signed copies: batch files.
        #[clap(required = true, num_args = 2..)]
        parts: Vec<PathBuf>,
        /// The combined batch file to create (it must not exist).
        #[clap(long)]
        out: PathBuf,
        /// Also judge it against this network's two sets BEFORE it is written.
        #[clap(long)]
        network: Option<String>,
    },
    /// Check a combined batch with the node's own offline check.
    RekeyVerify {
        #[clap(long)]
        network: String,
        /// The batch as hex, or `@path` to read it from a file.
        item: String,
        /// Judge the Foundation half against THESE hybrid keys (128 hex characters each; repeatable) instead of the network's set.
        #[clap(long = "foundation-key")]
        foundation_keys: Vec<String>,
        /// The same for the founder half (hybrid keys, 128 hex characters each).
        #[clap(long = "founder-key")]
        founder_keys: Vec<String>,
        /// With `--foundation-key`: how many of them must have signed.
        #[clap(long, default_value_t = 1)]
        foundation_threshold: u32,
        /// With `--founder-key`: how many of them must have signed.
        #[clap(long, default_value_t = 1)]
        founder_threshold: u32,
    },
    /// Join the partial signatures of ONE Foundation payment or term seal.
    Combine {
        /// The parts: files holding one hex line each (or the hex itself).
        #[clap(required = true)]
        parts: Vec<String>,
        /// Also judge the joined item against this network's Foundation set.
        #[clap(long)]
        network: Option<String>,
        #[clap(long)]
        out: Option<PathBuf>,
        #[clap(long)]
        json: bool,
    },
    /// Check an item with the node's own verifier and say which rule refused it.
    Verify {
        #[clap(long)]
        network: String,
        /// The item as hex, or `@path` to read it from a file.
        item: String,
        /// Say what the item is, when its bytes could be read as more than one kind.
        #[clap(long)]
        kind: Option<String>,
        /// Judge against THESE keys instead of the network's own (repeatable): hybrid keys, 128 hex characters each: the Foundation's for a payment or a seal,
        /// one city key for an award or a cancellation, the founder's for a checkpoint.
        #[clap(long = "key")]
        keys: Vec<String>,
        /// With `--key`: how many of them must have signed (default 1). Refused without `--key`.
        #[clap(long)]
        threshold: Option<u32>,
        /// Print one JSON object (the verdict and every field the signature covers) instead of text.
        #[clap(long)]
        json: bool,
    },
    /// Offer an item to a running node.
    Submit {
        #[clap(long)]
        grpc: String,
        /// The item as hex, or `@path` to read it from a file.
        item: String,
        #[clap(long)]
        kind: Option<String>,
    },
}

fn sign_context(network: &str, foundation: Option<&Foundation>, no_policy_check: bool) -> Result<SignContext, String> {
    Ok(SignContext {
        network: network_of(network)?,
        signer_index: foundation.map_or(0, |f| f.signer_index),
        partial: foundation.is_some_and(|f| f.partial),
        policy_check: !no_policy_check,
    })
}

/// The hex to stdout as one line (or one JSON object), to `out` if asked; refuses to write over the key.
fn emit(item: &Item, common: &Common, inputs: &[(&std::path::Path, &str)], extra: serde_json::Value) -> Result<(), String> {
    let wire = item.to_wire()?;
    let line = hex::encode(&wire);
    if let Some(out) = &common.out {
        refuse_to_overwrite_key(out, &common.key_file)?;
        refuse_to_overwrite_store(out)?;
        for (input, what) in inputs {
            refuse_to_overwrite(out, input, what)?;
        }
        std::fs::write(out, format!("{line}\n")).map_err(|e| format!("{}: {e}", out.display()))?;
        eprintln!("wrote {} bytes ({} hex characters) to {}", wire.len(), line.len(), out.display());
    }
    print_item(item, &line, wire.len(), common.json, extra);
    Ok(())
}

/// **What is about to be signed, on standard error, one field a line so that it can be compared with a source that did not carry the file; then,
/// at a terminal, a typed `yes`.** Anything else is an `Err` and nothing is signed. A script has no terminal on standard input and is not asked.
fn show_and_ask(network: tari_common::configuration::Network, items: &[(Kind, serde_json::Value)], yes: bool) -> Result<(), String> {
    // A value comes from a carried file: nothing in it may move the cursor of the terminal it is read on.
    let shown = |text: String| -> String { text.chars().map(|c| if c.is_control() { c.escape_unicode().to_string() } else { c.to_string() }).collect() };
    for (kind, fields) in items {
        eprintln!("to be signed on {network:?}: {}", kind.name());
        for (name, value) in fields.as_object().into_iter().flatten() {
            // The signatures are not in yet: an empty list of signers would read as a fault.
            if name == "signer_indices" {
                continue;
            }
            match value.as_array().filter(|list| list.iter().any(serde_json::Value::is_object)) {
                Some(list) => {
                    eprintln!("  {name}:");
                    for entry in list {
                        eprintln!("    {}", shown(entry.to_string()));
                    }
                },
                None => eprintln!("  {name}: {}", shown(value.to_string())),
            }
        }
    }
    if yes || !std::io::stdin().is_terminal() {
        return Ok(());
    }
    eprint!("Type `yes` to sign, anything else to stop: ");
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer).map_err(|e| e.to_string())?;
    if answer.trim() != "yes" {
        return Err("refused: you did not type `yes`: nothing is signed and nothing is written".to_string());
    }
    Ok(())
}

fn print_item(item: &Item, line: &str, bytes: usize, as_json: bool, extra: serde_json::Value) {
    if as_json {
        let mut v = json!({"kind": item.kind().name(), "wire_bytes": bytes, "signatures": item.signature_count(), "wire": line, "fields": item.fields()});
        if let (Some(v), Some(extra)) = (v.as_object_mut(), extra.as_object()) {
            v.extend(extra.clone());
        }
        println!("{v}");
    } else {
        println!("{line}");
    }
}

fn read_item(arg: &str, kind: Option<&str>) -> Result<Item, String> {
    let kind = kind.map(Kind::parse).transpose()?;
    Item::from_wire(&hex_or_file(arg)?, kind)
}

fn key_of(network: tari_common::configuration::Network, common: &Common) -> Result<sign::KeyMaterial, String> {
    read_key(network, &common.key_file, common.passphrase_fd)
}

/// The Foundation's hybrid key (Story 23.4).
fn foundation_key_of(network: tari_common::configuration::Network, common: &Common) -> Result<sign::FoundationKeyMaterial, String> {
    sign::read_foundation_key(network, &common.key_file, common.passphrase_fd)
}

/// Reads a batch file (one line of hex, as every item the tool writes).
fn read_batch(path: &std::path::Path) -> Result<CityRekeyBatch, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    // The file's own bytes are the batch: a line `@other-path` in a carried file is not followed.
    let compact: String = text.split_whitespace().collect();
    let wire = hex::decode(&compact).map_err(|e| format!("{}: not hex: {e}", path.display()))?;
    match Item::from_wire(&wire, Some(Kind::Rekey)) {
        Ok(Item::Rekey(batch)) => Ok(batch),
        Ok(_) => Err(format!("{} is not a re-key batch", path.display())),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// A batch file's one line, put in place whole: written beside `out` and renamed over it, so a failure never leaves half a batch and a hard link to
/// another file is replaced, never written through.
fn replace_file(out: &std::path::Path, line: &str) -> Result<(), String> {
    let mut beside = out.as_os_str().to_owned();
    beside.push(format!(".tmp-{}", std::process::id()));
    let beside = PathBuf::from(beside);
    let at = |e: std::io::Error| format!("{}: {e}", out.display());
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&beside).map_err(at)?;
    let written = writeln!(file, "{line}").and_then(|()| file.sync_all()).and_then(|()| std::fs::rename(&beside, out));
    if written.is_err() {
        let _ = std::fs::remove_file(&beside);
    }
    written.map_err(at)
}

fn sign_half(role: RekeyRole, half: RekeyHalf) -> Result<(), String> {
    let [key_file] = half.key_file.as_slice() else {
        return Err(format!(
            "refused: this command takes ONE key, the {} key, and {} were given: the two keys of a re-key never meet, on one machine or in one command",
            role.name(),
            half.key_file.len()
        ));
    };
    let cx = SignContext {
        network: network_of(&half.network)?,
        signer_index: half.signer_index,
        partial: false,
        policy_check: !half.no_policy_check,
    };
    let out = half.out.clone().unwrap_or_else(|| half.batch.clone());
    refuse_to_overwrite_key(&out, key_file)?;
    // The batch file itself may be rewritten. Any OTHER existing file (another store, a combined batch) is never written over.
    let in_place = out == half.batch || matches!((out.canonicalize(), half.batch.canonicalize()), (Ok(a), Ok(b)) if a == b);
    if !in_place && out.symlink_metadata().is_ok() {
        return Err(format!("{} exists and is not the batch file: the tool never writes over it (name a new --out)", out.display()));
    }
    // In place means the batch ITSELF: renaming over a link would replace the link and leave the batch it names unsigned.
    let out = if in_place { half.batch.canonicalize().unwrap_or(out) } else { out };
    // The key first: a key file this network does not take is refused before the batch is even read (a store is opened, passphrase and all, before it too).
    // Both roles' keys are hybrid (Stories 23.4 and 23.5).
    let hybrid;
    let key = match role {
        RekeyRole::Foundation => {
            hybrid = sign::read_foundation_key(cx.network, key_file, half.passphrase_fd)?;
            RekeyKey::Foundation(&hybrid)
        },
        RekeyRole::Founder => {
            hybrid = sign::read_founder_key(cx.network, key_file, half.passphrase_fd)?;
            RekeyKey::Founder(&hybrid)
        },
    };
    let mut batch = read_batch(&half.batch)?;
    batch.check_form().map_err(|e| format!("a node on {:?} would refuse this batch: {e}", cx.network))?;
    // What is about to be signed, from the bytes about to be signed: check it against your own list, received apart from the file.
    eprintln!("the {} half signs this batch on {:?}: {}", role.name(), cx.network, Item::Rekey(batch.clone()).fields());
    sign::sign_rekey_half(&cx, key, &mut batch)?;
    let item = Item::Rekey(batch);
    let wire = item.to_wire()?;
    // Never write (least of all over the batch) bytes the tool's own reader refuses, e.g. one signature over the most a half may carry.
    Item::from_wire(&wire, Some(Kind::Rekey)).map_err(|e| format!("refused: the signed batch would not read back ({e}); nothing is written"))?;
    let line = hex::encode(&wire);
    if in_place {
        replace_file(&out, &line)?;
    } else {
        // `create_new`: a file that appeared since the check above is still not written over.
        key_store::write_new(&out, format!("{line}\n").as_bytes())?;
    }
    eprintln!("wrote the batch with the {} half to {}", role.name(), out.display());
    print_item(&item, &line, wire.len(), half.json, serde_json::Value::Null);
    Ok(())
}

fn run(cli: Cli) -> Result<(), String> {
    match cli.command {
        Command::FoundationPay { common, foundation, seq, amount, to_pk, tag, purpose, expiry_height, fee, threshold } => {
            let cx = sign_context(&common.network, Some(&foundation), common.no_policy_check)?;
            let key = foundation_key_of(cx.network, &common)?;
            let spec = PaymentSpec {
                seq,
                amount,
                to_pk: unhex::<32>("--to-pk", &to_pk)?,
                tag: match &tag {
                    Some(t) => unhex::<32>("--tag", t)?,
                    None => [0u8; 32],
                },
                purpose: purpose.into_bytes(),
                fee,
                expiry_height,
                threshold,
            };
            let payment = sign::sign_payment_asked(&cx, &key, &spec, &mut |item| show_and_ask(cx.network, &[(item.kind(), item.fields())], common.yes))?;
            let extra = json!({"seq": payment.seq, "amount": payment.amount, "fee": payment.fee, "signer_index": foundation.signer_index, "partial": foundation.partial});
            emit(&Item::Payment(payment), &common, &[], extra)
        },
        Command::TermSeal { common, foundation, boundary, revision, entries, out_dir } => {
            let cx = sign_context(&common.network, Some(&foundation), common.no_policy_check)?;
            let key = foundation_key_of(cx.network, &common)?;
            let csv = std::fs::read_to_string(&entries).map_err(|e| format!("{}: {e}", entries.display()))?;
            let (seal, chunks) = sign::sign_term_seal_asked(&cx, &key, boundary, revision, &csv, &mut |items| {
                show_and_ask(cx.network, &items.iter().map(|item| (item.kind(), item.fields())).collect::<Vec<_>>(), common.yes)
            })?;
            std::fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
            let mut written = vec![("seal.hex".to_string(), Item::Seal(seal.clone()))];
            written.extend(chunks.iter().map(|c| (format!("chunk-{}.hex", c.index), Item::Chunk(c.clone()))));
            // Nothing is written over an input (the key, the entries), and a refused `--out` changes nothing on disk ...
            if let Some(out) = &common.out {
                refuse_to_overwrite_key(out, &common.key_file)?;
                refuse_to_overwrite_store(out)?;
                refuse_to_overwrite(out, &entries, "--entries")?;
            }
            for (name, _) in &written {
                let path = out_dir.join(name);
                refuse_to_overwrite_key(&path, &common.key_file)?;
                refuse_to_overwrite_store(&path)?;
                refuse_to_overwrite(&path, &entries, "--entries")?;
            }
            // ... and what an EARLIER, larger decision left here is removed first, so a node is never offered `chunk-3.hex` of a decision whose seal says 2 chunks.
            // Every one of them is judged before ANY is removed: a refusal on one leaves them all.
            let mut stale = Vec::new();
            for entry in std::fs::read_dir(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))? {
                let entry = entry.map_err(|e| e.to_string())?;
                let name = entry.file_name().to_string_lossy().into_owned();
                let is_chunk = name.strip_prefix("chunk-").and_then(|r| r.strip_suffix(".hex")).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
                if name == "seal.hex" || is_chunk {
                    // An input that happens to carry one of these names is refused, never deleted.
                    refuse_to_overwrite_key(&entry.path(), &common.key_file)?;
                    refuse_to_overwrite_store(&entry.path())?;
                    refuse_to_overwrite(&entry.path(), &entries, "--entries")?;
                    stale.push(entry.path());
                }
            }
            for path in &stale {
                std::fs::remove_file(path).map_err(|e| format!("{}: {e}", path.display()))?;
            }
            for (name, item) in &written {
                let path = out_dir.join(name);
                std::fs::write(&path, format!("{}\n", hex::encode(item.to_wire()?))).map_err(|e| format!("{}: {e}", path.display()))?;
            }
            eprintln!("wrote seal.hex and {} chunk file(s) to {}", chunks.len(), out_dir.display());
            let extra = json!({"boundary": boundary, "revision": revision, "chunks": chunks.len(), "total": seal.total.to_string(), "removals": seal.removals.len(),
                               "out_dir": out_dir.display().to_string()});
            emit(&Item::Seal(seal), &common, &[(entries.as_path(), "--entries")], extra)
        },
        Command::Award { common, terms } => {
            let network = network_of(&common.network)?;
            let key = sign::read_city_key(network, &common.key_file, common.passphrase_fd)?;
            let terms_path = terms;
            let terms = sign::parse_award_terms(&std::fs::read_to_string(&terms_path).map_err(|e| format!("{}: {e}", terms_path.display()))?)?;
            let city = terms.city;
            show_and_ask(network, &[(Kind::Award, sign::award_fields(&terms))], common.yes)?;
            let award = sign::sign_award(network, !common.no_policy_check, &key, terms)?;
            emit(&Item::Award(award), &common, &[(terms_path.as_path(), "--terms")], json!({"city": city}))
        },
        Command::Cancel { common, code, city, c } => {
            let network = network_of(&common.network)?;
            let key = sign::read_city_key(network, &common.key_file, common.passphrase_fd)?;
            let terms = phase1_math::CancelTerms { code: unhex::<32>("--code", &code)?, city, commitment: unhex::<32>("--c", &c)? };
            show_and_ask(network, &[(Kind::Cancel, sign::cancel_fields(&terms))], common.yes)?;
            let cancel = sign::sign_cancel(network, !common.no_policy_check, &key, terms)?;
            emit(&Item::Cancel(cancel), &common, &[], json!({"city": city}))
        },
        Command::Sync { common, c, payee } => {
            let network = network_of(&common.network)?;
            let key = key_of(network, &common)?;
            let (c, payee) = (unhex::<32>("--c", &c)?, unhex::<32>("--payee", &payee)?);
            show_and_ask(network, &[(Kind::StageAction, sign::sync_fields(&c, &sign::k1_public(&key)?, &payee))], common.yes)?;
            let sync = sign::sign_sync(network, &key, c, payee)?;
            emit(&Item::Stage(sync), &common, &[], json!({}))
        },
        Command::Checkpoint { common, height, hash } => {
            let network = network_of(&common.network)?;
            let key = sign::read_founder_key(network, &common.key_file, common.passphrase_fd)?;
            let hash = unhex::<32>("--hash", &hash)?;
            show_and_ask(network, &[(Kind::Checkpoint, sign::checkpoint_fields(height, &hash))], common.yes)?;
            let checkpoint = sign::sign_checkpoint_item(network, !common.no_policy_check, &key, height, hash)?;
            emit(&Item::Checkpoint(checkpoint), &common, &[], json!({"height": height}))
        },
        Command::Keygen { network, out, public_file, role, comment, passphrase_fd, i_am_offline_anyway } => {
            let request = KeygenRequest {
                network: network_of(&network)?,
                store: &out,
                public_file: &public_file,
                role: role.as_deref().map(KeyRole::parse).transpose().map_err(|e| format!("--role: {e}"))?,
                comment: comment.as_deref(),
                offline_anyway: i_am_offline_anyway,
                interfaces: std::path::Path::new(keygen::NETWORK_INTERFACES),
            };
            let made = keygen::keygen(&request, &mut || key_store::new_passphrase(passphrase_fd))?;
            eprintln!(
                "made a hybrid key: the sealed store is {}, the public file is {}. Back up the store and its passphrase, and test the backup with `city-key-public` (docs/authority-keys.md §1a)",
                out.display(),
                public_file.display()
            );
            println!("{}", made.public.line());
            println!("{}", made.fingerprint);
            Ok(())
        },
        Command::CityKeyPublic { network, key_file, seed_store, city, ceremony } => {
            let network = network_of(&network)?;
            if let (Some(seed_store), Some(city)) = (seed_store, city) {
                let env = CeremonyEnv::from_process();
                let rt = ceremony_runtime(&env, None);
                let hex = city_ceremony::key_public(network, &seed_store, city, &ceremony.access(), &rt, &mut || key_store::passphrase(ceremony.passphrase_fd))?;
                println!("{hex}");
                return Ok(());
            }
            let key_file = key_file.ok_or("--key-file or --seed-store is required")?;
            if ceremony.mainnet_ceremony || ceremony.i_am_offline_anyway {
                return Err("--mainnet-ceremony and --i-am-offline-anyway belong to --seed-store".to_string());
            }
            let (key, role) = sign::read_authority_key(network, &key_file, ceremony.passphrase_fd)?;
            let public = key.public();
            eprintln!("fingerprint {} {}", keygen::fingerprint(&public), role.word());
            println!("{}", hex::encode(public));
            Ok(())
        },
        Command::CitySeedMake { network, first, count, out, rehearsal, ceremony } => {
            let env = CeremonyEnv::from_process();
            let rt = ceremony_runtime(&env, None);
            let request = SeedMake {
                network: network_of(&network)?,
                first,
                count,
                out: &out,
                kind: if rehearsal { SeedKind::Rehearsal } else { SeedKind::Real },
                access: ceremony.access(),
            };
            let lines = city_ceremony::seed_make(&request, &rt, &mut || key_store::new_passphrase(ceremony.passphrase_fd))?;
            eprintln!("made a city-key seed store. Back it up and its passphrase, write the seed-id on paper, and test the backup with `city-key-public --seed-store` (docs/authority-keys.md §1c)");
            lines.iter().for_each(|l| println!("{l}"));
            Ok(())
        },
        Command::CityTable { network, seed_store, out, threads, ceremony } => {
            let env = CeremonyEnv::from_process();
            let rt = ceremony_runtime(&env, threads);
            let lines = city_ceremony::table_make(network_of(&network)?, &seed_store, &out, &ceremony.access(), &rt, &mut || key_store::passphrase(ceremony.passphrase_fd))?;
            lines.iter().for_each(|l| println!("{l}"));
            Ok(())
        },
        Command::CityTableJoin { network, parts, out } => {
            let paths: Vec<&std::path::Path> = parts.iter().map(PathBuf::as_path).collect();
            let lines = city_ceremony::table_join(network_of(&network)?, &paths, &out, &note)?;
            lines.iter().for_each(|l| println!("{l}"));
            Ok(())
        },
        Command::CityTableCheck { file } => {
            city_ceremony::table_check(&file)?.iter().for_each(|l| println!("{l}"));
            Ok(())
        },
        Command::CityTableVerify { network, seed_store, table, threads, ceremony } => {
            let env = CeremonyEnv::from_process();
            let rt = ceremony_runtime(&env, threads);
            let lines = city_ceremony::table_verify(
                network_of(&network)?,
                &seed_store,
                &table,
                &ceremony.access(),
                &rt,
                &mut || key_store::passphrase(ceremony.passphrase_fd),
            )?;
            lines.iter().for_each(|l| println!("{l}"));
            Ok(())
        },
        Command::CityDerive { network, seed_store, city, out, public_file, comment, table, ceremony } => {
            let env = CeremonyEnv::from_process();
            let rt = ceremony_runtime(&env, None);
            let request = Derive {
                network: network_of(&network)?,
                seed_store: &seed_store,
                city,
                out: &out,
                public_file: &public_file,
                comment: comment.as_deref(),
                table: table.as_deref(),
                access: ceremony.access(),
            };
            let lines = city_ceremony::derive_one(
                &request,
                &rt,
                &mut || key_store::passphrase(ceremony.passphrase_fd),
                &mut || key_store::new_passphrase(ceremony.passphrase_fd),
            )?;
            eprintln!(
                "made city {city}'s key: the sealed store is {}, the public file is {}. Hand the store and its passphrase to the city by the custody plan (docs/authority-keys.md §1c)",
                out.display(),
                public_file.display()
            );
            lines.iter().for_each(|l| println!("{l}"));
            Ok(())
        },
        Command::Fingerprint { public_file } => {
            println!("{}", keygen::read_public_file(&public_file)?.summary());
            Ok(())
        },
        Command::KeySeal { network, out, seed_fd, seed_file, passphrase_fd } => {
            let network = network_of(&network)?;
            if out.symlink_metadata().is_ok() {
                return Err(format!("{} exists: the tool never writes over an existing file here", out.display()));
            }
            let key = match seed_file {
                Some(path) if network != tari_common::configuration::Network::LocalNet => {
                    return Err(format!(
                        "refused on {network:?}: --seed-file reads a clear seed file ({}); on this network key-seal reads the seed from the terminal or from a pipe (--seed-fd)",
                        path.display()
                    ));
                },
                Some(path) => parse_key_file(&zeroize::Zeroizing::new(std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?))?,
                None => parse_key_file(&key_store::seed_text(seed_fd)?)?,
            };
            let passphrase = key_store::new_passphrase(passphrase_fd)?;
            let store = key_store::seal(&key, &passphrase)?;
            // What the operator compares with the published key. The file is reopened with the passphrase and must hold exactly this.
            let public = ed25519_public_of(&key.seed);
            key_store::write_new_verified(&out, &store, &passphrase, &public)?;
            eprintln!("sealed the key whose public half is {} into {}", hex::encode(public), out.display());
            println!("{}", hex::encode(public));
            Ok(())
        },
        Command::RekeyMake { network, city, new_key, revision, not_after_epoch, reason_code, reason, out } => {
            let network = network_of(&network)?;
            let spec = RekeySpec {
                city,
                new_key: unhex::<64>("--new-key", &new_key)?,
                revision,
                not_after_epoch,
                reason_code,
                reason: reason.into_bytes(),
            };
            let item = Item::Rekey(sign::make_rekey(network, &spec)?);
            let wire = item.to_wire()?;
            let line = hex::encode(&wire);
            key_store::write_new(&out, format!("{line}\n").as_bytes())?;
            eprintln!("wrote the unsigned batch ({} bytes) to {}: {}", wire.len(), out.display(), item.fields());
            println!("{line}");
            Ok(())
        },
        Command::RekeySignFoundation { half } => sign_half(RekeyRole::Foundation, half),
        Command::RekeySignFounder { half } => sign_half(RekeyRole::Founder, half),
        Command::RekeyCombine { parts, out, network } => {
            for part in &parts {
                refuse_to_overwrite(&out, part, "part")?;
            }
            let items = parts.iter().map(|p| read_batch(p).map(Item::Rekey)).collect::<Result<Vec<_>, _>>()?;
            let joined = combine(items)?;
            if let Some(network) = network {
                let network = network_of(&network)?;
                let v = verify(&joined, network, &Trust::Network)?;
                eprintln!("{}", v.says);
                if !v.accepted {
                    return Err(format!("the joined batch is refused on {network:?}: nothing is printed or written"));
                }
            }
            let wire = joined.to_wire()?;
            let line = hex::encode(&wire);
            key_store::write_new(&out, format!("{line}\n").as_bytes())?;
            eprintln!("wrote the combined batch ({} bytes) to {}", wire.len(), out.display());
            println!("{line}");
            Ok(())
        },
        Command::RekeyVerify { network, item, foundation_keys, founder_keys, foundation_threshold, founder_threshold } => {
            let network = network_of(&network)?;
            let Item::Rekey(batch) = read_item(&item, Some(Kind::Rekey.name()))? else { return Err("not a re-key batch".to_string()) };
            let none = |what: &str, threshold: u32| -> Result<Trust, String> {
                if threshold != 1 {
                    return Err(format!("--{what}-threshold is only for --{what}-key"));
                }
                Ok(Trust::Network)
            };
            let foundation = if foundation_keys.is_empty() {
                none("foundation", foundation_threshold)?
            } else {
                // Story 23.4: a Foundation key is the 64-byte hybrid key.
                Trust::SignerKeys {
                    keys: foundation_keys.iter().map(|k| unhex::<64>("foundation", k)).collect::<Result<_, _>>()?,
                    threshold: foundation_threshold,
                }
            };
            let founder = if founder_keys.is_empty() {
                none("founder", founder_threshold)?
            } else {
                // Story 23.5: a founder key is the 64-byte hybrid key.
                Trust::FounderKeys { keys: founder_keys.iter().map(|k| unhex::<64>("founder", k)).collect::<Result<_, _>>()?, threshold: founder_threshold }
            };
            let v = verify_rekey(&batch, network, &foundation, &founder)?;
            println!("rekey on {network:?} (genesis {}): {}", hex::encode(genesis_of(network)), v.says);
            println!("  fields: {}", Item::Rekey(batch).fields());
            if !v.accepted {
                return Err(format!("{network:?} refuses this rekey"));
            }
            Ok(())
        },
        Command::Combine { parts, network, out, json } => {
            let items = parts.iter().map(|p| read_item(p, None)).collect::<Result<Vec<_>, _>>()?;
            // `combine` itself refuses a repeated signer, parts of another body and a joined item the chain's form rules refuse.
            let joined = combine(items)?;
            // Judged FIRST: an item the network refuses is neither printed nor written, so it can never be piped on to `submit`.
            if let Some(network) = network {
                let network = network_of(&network)?;
                let v = verify(&joined, network, &Trust::Network)?;
                eprintln!("{}", v.says);
                if !v.accepted {
                    return Err(format!("the joined item is refused on {network:?}: nothing is printed or written"));
                }
            }
            let wire = joined.to_wire()?;
            let line = hex::encode(&wire);
            if let Some(out) = &out {
                refuse_to_overwrite_store(out)?;
                for part in parts.iter().filter_map(|p| p.strip_prefix('@')) {
                    refuse_to_overwrite(out, std::path::Path::new(part), "part")?;
                }
                std::fs::write(out, format!("{line}\n")).map_err(|e| format!("{}: {e}", out.display()))?;
                eprintln!("wrote {} bytes to {}", wire.len(), out.display());
            }
            print_item(&joined, &line, wire.len(), json, serde_json::Value::Null);
            Ok(())
        },
        Command::Verify { network, item, kind, keys, threshold, json } => {
            let network = network_of(&network)?;
            if keys.is_empty() && threshold.is_some() {
                return Err("--threshold is only for --key: the network's own set has its own threshold".to_string());
            }
            let item = read_item(&item, kind.as_deref())?;
            let trust = if keys.is_empty() {
                Trust::Network
            } else if matches!(item, Item::Award(_) | Item::Cancel(_)) {
                // Story 23.3: an award or a cancellation is judged by one hybrid city key, 64 bytes (128 hex characters).
                match keys.as_slice() {
                    [key] if threshold.is_none() || threshold == Some(1) => Trust::CityKey(unhex::<64>("--key", key)?),
                    _ => return Err("an award or a cancellation is judged by exactly one key, the city's (128 hex characters), and no --threshold".to_string()),
                }
            } else if matches!(item, Item::Payment(_) | Item::Seal(_)) {
                // Story 23.4: a payment or a seal is judged by hybrid Foundation keys, 64 bytes each.
                Trust::SignerKeys { keys: keys.iter().map(|k| unhex::<64>("--key", k)).collect::<Result<_, _>>()?, threshold: threshold.unwrap_or(1) }
            } else if matches!(item, Item::Checkpoint(_)) {
                // Story 23.5: a checkpoint is judged by hybrid founder keys, 64 bytes each.
                Trust::FounderKeys { keys: keys.iter().map(|k| unhex::<64>("--key", k)).collect::<Result<_, _>>()?, threshold: threshold.unwrap_or(1) }
            } else {
                // A sync, a chunk or a re-key takes no `--key`: what was typed is not read, and `verify` refuses the flag by name for the kind.
                Trust::FounderKeys { keys: vec![[0u8; 64]; keys.len()], threshold: threshold.unwrap_or(1) }
            };
            let v = verify(&item, network, &trust)?;
            if json {
                println!("{}", json!({"kind": item.kind().name(), "network": format!("{network:?}"), "genesis": hex::encode(genesis_of(network)),
                                      "accepted": v.accepted, "says": v.says, "fields": item.fields()}));
            } else {
                println!("{} on {network:?} (genesis {}): {}", item.kind().name(), hex::encode(genesis_of(network)), v.says);
                println!("  fields: {}", item.fields());
            }
            if !v.accepted {
                return Err(format!("{network:?} refuses this {}", item.kind().name()));
            }
            Ok(())
        },
        Command::Submit { grpc, item, kind } => {
            let item = read_item(&item, kind.as_deref())?;
            println!("{}", sign::submit(&grpc, &item)?);
            Ok(())
        },
    }
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("agc_sign: {e}");
            ExitCode::FAILURE
        },
    }
}
