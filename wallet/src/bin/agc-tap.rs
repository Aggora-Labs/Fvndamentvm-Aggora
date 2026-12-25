//! `agc-tap` (Story 28.4): gives first test coins to whoever asks, from the tap's own wallet, on a TEST network. `[CANDIDATE]`; the coins are worth nothing.
//!
//! ```text
//! agc-tap --wallet FILE [--passphrase-stdin] [--network test|local] miner-key
//! agc-tap --wallet FILE [--passphrase-stdin] [--network test|local] --node HOST:PORT [--amount AGC] [--every-hours N] [--per-day N] pay ADDRESS
//! ```
//!
//! It is a command, not a service: it listens on nothing. It holds no signing or proving code of its own: a payment is `wallet::route::send_through_node`, the
//! route `agc-wallet send` takes. It takes no key file and spends only notes under the wallet's own address key, so mined coins paid to `miner-key` and the
//! change of earlier payments; never a note under a one-time key, a Foundation payment among them. `docs/operations/test-coins.md` says how to run it.
//!
//! **The record** is `FILE.tap` beside the wallet file: who was sent what, and when. It is read and written only while the wallet store is open, and the store's
//! lock lets one command at a time hold it, so two requests at one moment cannot both pass the limit. A request is written there BEFORE anything is built, and
//! taken out again only if the wallet built no payment: after a crash, or a node that did not answer, it still counts.
//!
//! **Exit status:** 0 sent; 2 refused by a limit; 3 a payment was built but the node did not take it (it counts, and may still arrive); 1 anything else, nothing sent.
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use agc_constants::Network;
use serde::{Deserialize, Serialize};
use wallet::grpc::GrpcTransport;
use wallet::hash::Hasher;
use wallet::keys::Keys;
use wallet::pair::PairAddress;
use wallet::plonk::prover::Circuit;
use wallet::route::{self, DefaultProver, SendRequest};
use wallet::send::SpendSettings;
use wallet::store::Store;
use wallet::{city, view};
use zeroize::Zeroizing;

const COIN: u64 = 1_000_000_000;
const DAY: u64 = 86_400;
const USAGE: &str = "usage: agc-tap --wallet FILE [--passphrase-stdin] [--network test|local] miner-key | agc-tap --wallet FILE [--passphrase-stdin] [--network test|local] --node HOST:PORT [--amount AGC] [--every-hours N] [--per-day N] pay ADDRESS";

/// Why a request did not end in coins sent. Each has its exit status (module doc).
enum Stop {
    Nothing(String),
    Limit(String),
    Counted(String),
}

impl From<String> for Stop {
    fn from(why: String) -> Stop {
        Stop::Nothing(why)
    }
}

/// One request that counts against the limits.
#[derive(Serialize, Deserialize)]
struct Entry {
    /// The recipient's spend public key, in hex: one recipient however its address text is written.
    to: String,
    /// Base units.
    amount: u64,
    /// Unix seconds.
    at: u64,
    /// `started` (stopped before an answer), `sent` (the node took it) or `unsettled` (built, not taken).
    state: String,
}

struct Args {
    wallet: PathBuf,
    pass_from_stdin: bool,
    network: Network,
    node: Option<String>,
    amount: u64,
    every: u64,
    per_day: usize,
    /// `Some(address)` for `pay`, `None` for `miner-key`.
    pay: Option<String>,
}

/// Flags come before the command and `pay` takes exactly ONE argument, the last: what an asker typed is read as an address and never as a setting of the tap.
fn parse(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let (mut wallet, mut network, mut node) = (None, None, None);
    let (mut amount, mut hours, mut per_day) = (None, None, None);
    let mut pass_from_stdin = false;
    let pay = loop {
        let a = args.next().ok_or(USAGE)?;
        match a.as_str() {
            "miner-key" => break None,
            "pay" => break Some(args.next().ok_or("pay needs the asker's address")?),
            "--passphrase-stdin" => pass_from_stdin = true,
            "--wallet" | "--network" | "--node" | "--amount" | "--every-hours" | "--per-day" => {
                let v = args.next().ok_or_else(|| format!("{a} needs a value"))?;
                let slot = match a.as_str() {
                    "--wallet" => &mut wallet,
                    "--network" => &mut network,
                    "--node" => &mut node,
                    "--amount" => &mut amount,
                    "--every-hours" => &mut hours,
                    _ => &mut per_day,
                };
                if slot.replace(v).is_some() {
                    return Err(format!("{a} given twice"));
                }
            },
            _ => return Err(format!("unknown argument {a:?}. {USAGE}")),
        }
    };
    if args.next().is_some() {
        return Err("nothing may follow the address (flags come before the command); nothing was sent".into());
    }
    let network = match network.as_deref() {
        None | Some("test") => Network::TestNet,
        Some("local") => Network::LocalNet,
        Some("main") => return Err("the tap never runs on MainNet".into()),
        Some(_) => return Err("--network needs test or local".into()),
    };
    let number = |v: Option<String>, flag: &str, default: u64| match v {
        None => Ok(default),
        Some(v) => v.parse::<u64>().ok().filter(|n| *n > 0).ok_or_else(|| format!("{flag} needs a whole number above zero")),
    };
    Ok(Args {
        // Never the wallet's default file: that is a person's own wallet.
        wallet: wallet.ok_or("--wallet FILE is required: the tap's own wallet file")?.into(),
        pass_from_stdin,
        network,
        node,
        amount: number(amount, "--amount", 10)?.checked_mul(COIN).ok_or("--amount is too large")?,
        every: number(hours, "--every-hours", 24)?.saturating_mul(3_600),
        per_day: usize::try_from(number(per_day, "--per-day", 20)?).map_err(|_| "--per-day is too large")?,
        pay,
    })
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(stop) => {
            let (code, why) = match stop {
                Stop::Nothing(why) => (1, why),
                Stop::Limit(why) => (2, why),
                Stop::Counted(why) => (3, why),
            };
            eprintln!("{why}");
            ExitCode::from(code)
        },
    }
}

fn run() -> Result<(), Stop> {
    let args = parse(std::env::args().skip(1))?;
    // One file, one record and one lock, however the path is written.
    let path = std::fs::canonicalize(&args.wallet).map_err(|e| format!("{}: {e}", args.wallet.display()))?;
    let passphrase = passphrase(args.pass_from_stdin)?;
    // The store's lock is held until this function returns (Story 18.5): the check of the limit, the send and the record are one step to any other command.
    let mut store = Store::open(&path, passphrase.as_str()).map_err(|e| e.to_string())?;
    if store.network().map_err(|e| e.to_string())? == Network::MainNet {
        return Err("this is a MainNet wallet file, and the tap never runs on MainNet".to_string().into());
    }
    store.require_network(args.network).map_err(|e| e.to_string())?;
    let mut h = Hasher::new().map_err(|e| e.to_string())?;
    let entropy = store.entropy().map_err(|e| e.to_string())?;
    let keys = Keys::from_entropy(&entropy, args.network, &mut h).map_err(|e| e.to_string())?;
    match &args.pay {
        None => {
            println!("{}", hex(&keys.address().pk));
            Ok(())
        },
        Some(address) => pay(&args, &path, &mut store, &mut h, &keys, address),
    }
}

fn pay(args: &Args, path: &Path, store: &mut Store, h: &mut Hasher, keys: &Keys, address: &str) -> Result<(), Stop> {
    let node = args.node.as_deref().ok_or("pay needs --node HOST:PORT".to_string())?;
    let recipient = PairAddress::from_text_for(address, args.network).map_err(|e| e.to_string())?;
    let to = hex(&recipient.pk);

    let mut name = path.as_os_str().to_owned();
    name.push(".tap");
    let record_path = PathBuf::from(name);
    let mut record = read_record(&record_path)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_secs();
    // An entry from the future (a clock set back) is inside every window.
    let age = |e: &Entry| now.saturating_sub(e.at);
    if record.iter().any(|e| e.to == to && age(e) < args.every) {
        return Err(Stop::Limit(format!("Refused: that address was already served in the last {} hour(s). Nothing was sent.", args.every / 3_600)));
    }
    if record.iter().filter(|e| age(e) < DAY).count() >= args.per_day {
        return Err(Stop::Limit(format!("Refused: the tap has served {} request(s) in the last 24 hours, its limit. Nothing was sent.", args.per_day)));
    }

    let chosen = city::resolve(store.default_city(), None).map_err(|e| format!("Nothing was sent: {e} (the tap's wallet needs one: agc-wallet city set)"))?;
    // Loopback only: the operator's own node.
    let transport = GrpcTransport::new(node).map_err(|_| "Nothing was sent: --node must be the address of your own node on this machine".to_string())?.with_network(args.network);
    let term = transport.term(None).ok();
    if let Some(view) = &term {
        wallet::term::check_city(chosen.city, view).map_err(|e| format!("Nothing was sent: {e}"))?;
    }
    let settings = SpendSettings { removed: term.as_ref().map(wallet::term::removed_cities).unwrap_or_default(), ..SpendSettings::default() };

    let built_before = store.sent_records().map_err(|e| e.to_string())?.len();
    record.push(Entry { to, amount: args.amount, at: now, state: "started".into() });
    write_record(&record_path, &record).map_err(|e| format!("Nothing was sent: the tap's record could not be written ({e})"))?;

    let request = SendRequest { recipient, amount: args.amount, city: chosen.city, network: args.network, epoch: None, settings };
    let (one, two) = (DefaultProver(Circuit::One), DefaultProver(Circuit::Two));
    let result = route::send_through_node(store, h, keys, node, &transport, &request, &route::outbox_dir(path), &one, &two);
    // The wallet records a payment before it writes or offers it, so no new record means no payment exists for this request.
    let built = store.sent_records().map_or(true, |r| r.len() != built_before);
    let (state, outcome) = match result {
        Ok(sent) if sent.offered.settles() => ("sent", Ok(())),
        Ok(sent) => ("unsettled", Err(Stop::Counted(format!("A payment was built, and your node did not say it holds it. It is kept at {}: settle it with `agc-wallet submit` before the tap can send again.", sent.path.display())))),
        Err(stop) if built => ("unsettled", Err(Stop::Counted(stop.to_string()))),
        Err(stop) => {
            record.pop();
            write_record(&record_path, &record).map_err(|e| format!("{stop} The request could not be taken out of the tap's record again ({e}), so it counts."))?;
            return Err(Stop::Nothing(stop.to_string()));
        },
    };
    if let Some(entry) = record.last_mut() {
        entry.state = state.into();
    }
    // The request counts already; only its state is at stake here.
    if let Err(e) = write_record(&record_path, &record) {
        eprintln!("The tap's record still says \"started\" for this request: {e}");
    }
    outcome?;
    println!("Sent {} of test coins. The node took the payment; it is not in a block yet.", view::agc(u128::from(args.amount)));
    Ok(())
}

/// No record file yet is an empty record. One that cannot be read stops the tap: a limit nobody can check is not passed.
fn read_record(path: &Path) -> Result<Vec<Entry>, String> {
    let stopped = |e: &dyn std::fmt::Display| format!("Nothing was sent: the tap's record {} cannot be read ({e})", path.display());
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| stopped(&e)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(stopped(&e)),
    }
}

/// Written whole to a sibling, synced, and renamed over the record, so a crash leaves the old record or the new one.
fn write_record(path: &Path, record: &[Entry]) -> std::io::Result<()> {
    let mut name = path.as_os_str().to_owned();
    name.push(".tmp");
    let tmp = PathBuf::from(name);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&tmp)?;
    file.write_all(&serde_json::to_vec(record).map_err(std::io::Error::other)?)?;
    file.sync_all()?;
    std::fs::rename(&tmp, path)?;
    // `path` is canonical (from the wallet's), so it has a parent.
    std::fs::File::open(path.parent().unwrap_or(Path::new(".")))?.sync_all()
}

/// From the terminal without echo, or the first line of standard input. Never an argument or the environment.
fn passphrase(from_stdin: bool) -> Result<Zeroizing<String>, String> {
    if !from_stdin {
        return rpassword::prompt_password("Passphrase: ").map(Zeroizing::new).map_err(|e| e.to_string());
    }
    let mut line = Zeroizing::new(String::new());
    std::io::stdin().lock().read_line(&mut line).map_err(|e| e.to_string())?;
    Ok(Zeroizing::new(line.trim_end_matches(['\n', '\r']).to_string()))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
