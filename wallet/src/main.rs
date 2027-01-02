//! `agc-wallet`: the CLI (D-18: CLI first; a GUI follows on the same crate).
//!
//! ```text
//! agc-wallet [--wallet FILE] [--passphrase-stdin] create [--network main|test|local]
//! agc-wallet [--wallet FILE] [--passphrase-stdin] restore [--network main|test|local]
//! agc-wallet [--wallet FILE] [--passphrase-stdin] list [--diagnostic] [--all] [--epoch N] [--network main|test|local]
//! agc-wallet [--wallet FILE] [--passphrase-stdin] address [--network main|test|local]
//! agc-wallet [--wallet FILE] [--passphrase-stdin] sent   (Story 21.26a: what this wallet built: whom each payment pays, how much, the output's opening)
//! agc-wallet [--wallet FILE] [--passphrase-stdin] import-note --commitment HEX --amount N --rseed HEX --stamp E [--network main|test|local]   (Story 22.15: record the opening of a payment the scan did not find, which `sent` prints on the sender's side; no network request)
//! agc-wallet [--wallet FILE] [--passphrase-stdin] receipt PAYMENT [--node HOST:PORT]   (Story 21.26b: writes PAYMENT.agcreceipt beside the wallet file: the opening of the recipient's output, the block and the evidence; with --node, and only if the wallet holds no evidence, asks that node for it once, which names the payment to it)
//! agc-wallet compare-archive --node HOST:PORT --second-node HOST:PORT   (Story 21.11: the archived payments' blocks and a margin, as headers, on two nodes; no payment is sent)
//! agc-wallet check-receipt FILE --node HOST:PORT [--second-node HOST:PORT]   (Story 21.26b: needs no wallet; checks a receipt on a node YOU choose and says whose word the block stands on)
//! agc-wallet [--wallet FILE] [--passphrase-stdin] city show [--node HOST:PORT] | search TEXT | set INDEX [--node HOST:PORT] | set NAME [COUNTRY] [--node HOST:PORT]
//! agc-wallet [--wallet FILE] [--passphrase-stdin] check-blocks --node HOST:PORT [--from H] [--to H] [--network main|test|local]   (reads whole blocks and looks for a payment a node kept `scan` from finding; changes nothing; no proof of work is checked)
//! agc-wallet [--wallet FILE] [--passphrase-stdin] scan --node HOST:PORT [--network main|test|local] [--scan-bucket BLOCKS] [--counts]   (Story 3.7: look for your coins, keep your own note tree; Story 22.15: --counts prints what the scan read)
//! agc-wallet [--wallet FILE] [--passphrase-stdin] rescan --node HOST:PORT [--from H] [--max-payers N] [--network main|test|local] [--scan-bucket BLOCKS] [--counts]   (Story 18.4: forget what was scanned and scan again; keeps the seed, award keys and outbox. `--max-payers`: keep more one-time payers, in this and later scans)
//! agc-wallet [--wallet FILE] [--passphrase-stdin] send --to ADDRESS --amount N --node HOST:PORT [--city INDEX] [--epoch N] [--network main|test|local] [--despite-node-claim] [--prefer-age-zero] [--publish-my-city] [--scan-bucket BLOCKS]
//! agc-wallet [--wallet FILE] [--passphrase-stdin] send --details-stdin --node HOST:PORT [...]   (Story 22.14: `to`, `amount` and `city` come from standard input, after the passphrase, one `KEY VALUE` line each)
//! agc-wallet [--wallet FILE] [--passphrase-stdin] submit FILE --node HOST:PORT   (Story 3.7: offer a payment kept in the outbox again; asks the node first; Story 22.14: asks the passphrase, the file is sealed)
//! agc-wallet [--wallet FILE] [--passphrase-stdin] status --node HOST:PORT [--second-node HOST:PORT] [--network main|test|local]   (Story 16.6, Story 22.11: settle each payment the scan has decided with no node asked; ask the node about ONE other payment a run; the second node is asked nothing about a payment)
//! agc-wallet [--wallet FILE] [--passphrase-stdin] abandon FILE   (Story 18.5: let go of a payment no block holds, in outbox/ or outbox/refused/, after a warning and a typed confirmation)
//! agc-wallet [--wallet FILE] [--passphrase-stdin] award-pk --c HEX [--network main|test|local]   (Story 9.13: the one-time key for an award; prints it)
//! agc-wallet [--wallet FILE] [--passphrase-stdin] award-pk --details-stdin [--network main|test|local]   (Story 22.14: the line `c HEX` follows the passphrase on standard input)
//! agc-wallet [--wallet FILE] [--passphrase-stdin] checkpoint add FILE | show | clear --yes [--network main|test|local]   (Story 21.31: the founder checkpoint this wallet holds, `wallet::founder`)
//! agc-wallet [--wallet FILE] [--passphrase-stdin] sweep --node HOST:PORT [--epoch N] [--network main|test|local] [--despite-node-claim] [--scan-bucket BLOCKS]   (Story 9.13: a release, alone, at its age)
//! ```
//!
//! ⭐ **Story 3.7: `scan`, `send` and `sweep` work against a node, end to end.** `scan` brings the wallet to the node's tip and keeps the wallet's OWN note
//! tree, checked against the node's note root (a node that serves no root is refused as too old to spend against). `send` and `sweep` scan first, build the
//! payment from the wallet's own membership path, write it to `outbox/` beside the wallet file, ask the node where it is, offer it, and print the node's
//! answer as the node gave it. Nothing is ever deleted from the outbox by these commands. The library behind them is `wallet::route`.
//! ⭐ **Story 21.10 (D-835): a refusal is one node's word.** A refused payment holds its note in `outbox/refused/`, and `send` builds nothing while it does,
//! unless the wallet's scan records it as mined in a checked block (`route::refused_stop`). `scan`, `rescan`, `send` and `sweep` let a refused or unanswered
//! payment go, to `outbox/abandoned/`, only when the wallet's own scan shows that the chain it scanned can no longer take its bytes (`route::hold_of`; no
//! proof of work is checked, D-803), and `scan`, `rescan` and `list` say why each other one is held.
//!
//! ⭐ **Story 22.14 (D-836, L16): the files are sealed and the details can stay off the process list.** Each payment file of `outbox/`, `outbox/refused/`,
//! `outbox/abandoned/` and `archive/`, and each archive record, is sealed under a key from the seed (`wallet::seal`) and named by a keyed hash, so a person with the
//! device and no passphrase does not read what was spent; a file written before is plain, read as it is and never rewritten. `--details-stdin` (for `send` and
//! `award-pk` only) takes the recipient, amount and city (`c`) from standard input, one `KEY VALUE` line each, after the passphrase: ⚠️ an ARGUMENT (`--to`,
//! `--amount`, `--city`, `--c`, `--node`, `city set`'s value, `--wallet`'s path) stays visible to other users of the machine while the command runs, and a shell
//! may keep it.
//!
//! ⭐ **Story 22.8 (D-836): two flags on `send`, never stored settings.** A spend whose tuple owes nothing (the note was received this epoch) credits no city, so the wallet
//! publishes a city DRAWN at random from the cities live now (never one the node lists as removed) instead of the chosen one; `--publish-my-city` publishes the chosen city
//! anyway. A two-input payment draws for each such tuple on its own. `--prefer-age-zero` takes a covering note received this epoch before an older one (the default does the
//! reverse; `docs/wallet/wallet-ux.md` says what each costs in privacy).
//!
//! ⭐ **Story 22.9 (D-836, L12): `--scan-bucket BLOCKS`** (`scan`, `rescan`, `send` and `sweep`; a multiple of 16, from 16 to 8,192; never stored). A scan starts from the
//! start of the bucket that holds the height it resumes from and reads the blocks of the bucket below that height again, so the node learns where this wallet stopped only to
//! within a bucket. The default bucket is 16 blocks; a wider one costs up to a bucket of download a scan (`docs/wallet/wallet-ux.md` rule 3).
//!
//! `--node` (Story 10.6) asks a node whether the city the wallet would publish is announced for removal by the Foundation (a warning with the epochs of
//! notice and the way to choose again) or already removed (the chain refuses a payment that names a removed city, so by default the wallet builds none).
//! ⭐ **Story 21.5 (D-835): both are that node's CLAIM, and each sentence begins by saying so.** `send` and `sweep` run the same check; `--despite-node-claim`
//! builds the payment although the node says its city is removed, says whose claim was set aside and that the chain may refuse it, and never changes the
//! city. The question the node is asked names no city.
//!
//! ⭐ **Story 16.6 (D-803): whose word it is.** A node address that is not loopback is refused unless `--allow-plaintext` is passed, or the address is `https://` with the node's certificate pinned by `--node-cert-sha256` (Story 21.24b, `wallet::pinned_tls`; credentials from `--node-auth-file` or `AGC_NODE_AUTH`). `status`
//! settles each payment the wallet's own scan has decided (Story 21.9) with NO node asked: it is MOVED to `archive/` beside the outbox, never deleted, once its record is deep enough
//! (⭐ Story 22.11, D-836: a node is never handed the outbox as a set; of the payments the scan cannot decide ONE a run, drawn at random, is asked of the wallet's own node, and a
//! `--second-node`, never defaulted, is named and asked nothing about any payment). Every sentence about a payment names its source
//! (`wallet::words`) and none says anything is beyond undoing: the wallet does not verify proof of work.
//! Story 21.22: `scan --second-node` works in a copy of the wallet file and removes it when it ends; if the process is killed, the next command that opens the
//! wallet removes it (`Store::open`).
//! Story 21.4 and Story 21.9: `status` does not scan. It archives a payment only on the record the wallet's own scan made of it (`wallet::inclusion`), at a
//! depth counted to the wallet's own tip (the block the last `scan` reached; with a note tree, its last checked block). A node's claim of a block with no
//! record is still counted to the lower of the two tips, and said as the node's.
//!
//! ⭐ **D-902 (Story 24.7): a wallet file is for ONE network**, the one `create` or `restore` was given (MainNet when none was). Each network has its own keys.
//! `list`, `address`, `send`, `sweep`, `scan`, `rescan`, `status` and `award-pk` refuse any other network, a missing `--network` included (it means MainNet).
//! `city`, `sent`, `abandon` and `submit` derive no key and take no network.
//!
//! With `--passphrase-stdin` the passphrase is the next line of standard input (twice for `create`/`restore`), else it
//! is asked for on the terminal without echo. It is never taken from an argument or the environment.
//! Presentation is deliberately minimal and replaceable (spec: "keep presentation minimal").
use rand::seq::SliceRandom;
use std::io::{BufRead, IsTerminal, Write};
use std::path::PathBuf;
use agc_constants::Network;
use wallet::city::{self, Roster};
use wallet::hash::Hasher;
use wallet::hash::Field;
use wallet::keys::Keys;
use wallet::plonk::prover::{Figures, PlonkProof, PlonkProve, Witness};
use wallet::send::SendError;
use wallet::store::{Kdf, Store, StoreError};
use wallet::submit;
use wallet::view;
use zeroize::Zeroizing;

const ACK: &str = "I understand that losing my seed means losing my coins permanently";

/// The shortest passphrase of a new wallet file, as the authority key stores ask: whoever copies the file can try passphrases against it.
const MIN_PASSPHRASE_BYTES: usize = 12;

struct Io {
    stdin: std::io::StdinLock<'static>,
    pass_from_stdin: bool,
}

impl Io {
    fn line(&mut self) -> Result<String, String> {
        let mut s = String::new();
        let n = self.stdin.read_line(&mut s).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("input ended".into());
        }
        Ok(s.trim_end_matches(['\n', '\r']).to_string())
    }

    fn ask(&mut self, prompt: &str) -> Result<String, String> {
        print!("{prompt}");
        std::io::stdout().flush().ok();
        self.line()
    }

    fn passphrase(&mut self, prompt: &str) -> Result<Zeroizing<String>, String> {
        if self.pass_from_stdin {
            self.line().map(Zeroizing::new)
        } else {
            rpassword::prompt_password(prompt).map(Zeroizing::new).map_err(|e| e.to_string())
        }
    }

    /// ⭐ Story 22.14: the details of `cmd` (`send` or `award-pk`), read from standard input AFTER the passphrase: one `KEY VALUE` line each, to an empty line or the
    /// end of input. A refusal names a line's number and key and never its value.
    fn details(&mut self, cmd: &str) -> Result<wallet::details::Details, String> {
        let mut text = Zeroizing::new(String::new());
        loop {
            let mut line = Zeroizing::new(String::new());
            // `take` bounds one line too: 4097 bytes is one over the cap, so a stream with no newline is refused below, never read without end.
            let n = std::io::Read::take(&mut self.stdin, 4097).read_line(&mut line).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            let empty = line.trim_end_matches(['\n', '\r']).is_empty();
            // A few short lines at most: a stream that never ends or never breaks a line is refused, not read into memory without end.
            if text.len() + line.len() > 4096 {
                return Err(wallet::words::details_refused("the details are longer than 4096 bytes"));
            }
            text.push_str(&line);
            if empty {
                break;
            }
        }
        wallet::details::parse_details(cmd, &text).map_err(|e| wallet::words::details_refused(&e))
    }

    fn new_passphrase(&mut self) -> Result<Zeroizing<String>, String> {
        loop {
            let a = self.passphrase("Passphrase: ")?;
            // Asked of a NEW file alone: one sealed under a shorter passphrase still opens, its owner's coins being in it.
            if a.len() < MIN_PASSPHRASE_BYTES {
                let said = format!("A new wallet's passphrase has at least {MIN_PASSPHRASE_BYTES} bytes.");
                // From a pipe there is no asking again: the next line is the repeat or the answer to a later question.
                if self.pass_from_stdin {
                    return Err(format!("{said} Nothing was created."));
                }
                println!("{said}");
                continue;
            }
            let b = self.passphrase("Passphrase again: ")?;
            if a == b {
                return Ok(a);
            }
            println!("Those two did not match. Nothing was created.");
        }
    }
}

/// The user's yes, between a payment's figures and its proof (wallet-ux 6.2). One value answers for the provers of both circuits.
struct Confirm<'a> {
    io: std::cell::RefCell<&'a mut Io>,
    roster: &'a Roster,
    /// Whom the payment pays, as it is shown.
    to: String,
    /// `--yes`.
    assume_yes: bool,
}

/// A shipped prover that is reached only through [`Confirm`].
struct Confirmed<'a> {
    confirm: &'a Confirm<'a>,
    prover: wallet::route::DefaultProver,
}

impl PlonkProve for Confirmed<'_> {
    fn approve(&self, figures: &Figures) -> Result<(), SendError> {
        let c = self.confirm;
        let cities: Vec<String> = figures.published.iter().map(|(city, _)| c.roster.get(*city).map(|x| x.describe()).unwrap_or_else(|_| format!("index {city}"))).collect();
        println!("{}", wallet::words::before_proving(&c.to, figures, &cities));
        // A question only where a person can answer it: with anything but a terminal on standard input, scripts go on as they did.
        if c.assume_yes || !std::io::stdin().is_terminal() {
            return Ok(());
        }
        match c.io.borrow_mut().ask(wallet::words::ASK_BEFORE_PROVING) {
            Ok(a) if a.trim() == "yes" => Ok(()),
            _ => Err(SendError::NotConfirmed),
        }
    }

    fn prove(&self, witness: &Witness) -> Result<PlonkProof, SendError> {
        self.prover.prove(witness)
    }
}

fn default_path() -> PathBuf {
    // The XDG spec: an empty value is treated as unset, never as the current directory.
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("agc-wallet").join("wallet.agcw")
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // Story 28.7: before anything is opened. The release build sets `AGC_COMMIT`; a build of your own says `unknown`.
    if args.first().map(String::as_str) == Some("--version") {
        println!("agc-wallet {}-{}", env!("CARGO_PKG_VERSION"), option_env!("AGC_COMMIT").unwrap_or("unknown"));
        return Ok(());
    }
    let mut path = default_path();
    let mut pass_from_stdin = false;
    let mut diagnostic = false;
    let mut all = false;
    let mut epoch: Option<u32> = None;
    let mut network = Network::MainNet;
    let mut cmd = None;
    let (mut to, mut amount, mut city_override): (Option<String>, Option<String>, Option<String>) = (None, None, None);
    let mut award_c: Option<String> = None;
    let mut node: Option<String> = None;
    let mut second_node: Option<String> = None;
    let mut allow_plaintext = false;
    // Story 21.24b: the pin of the node's certificate, and the file that holds the node's `username:password`.
    let mut node_cert_sha256: Option<String> = None;
    let mut node_auth_file: Option<String> = None;
    let mut despite_node_claim = false;
    let (mut prefer_age_zero, mut publish_my_city) = (false, false);
    let mut details_stdin = false;
    let mut assume_yes = false;
    let mut from: Option<u64> = None;
    let mut count: Option<u64> = None;
    let mut max_payers: Option<usize> = None;
    // Story 22.15: the opening `import-note` takes (`--amount` is shared with `send`), and `--counts` for `scan` and `rescan`.
    let (mut commitment, mut rseed, mut stamp): (Option<String>, Option<String>, Option<String>) = (None, None, None);
    let mut counts = false;
    let mut scan_bucket: Option<u64> = None;
    let mut rest: Vec<String> = Vec::new();
    while !args.is_empty() {
        let a = args.remove(0);
        match a.as_str() {
            "--wallet" => path = PathBuf::from(args.first().ok_or("--wallet needs a file")?.clone()),
            "--passphrase-stdin" => pass_from_stdin = true,
            "--diagnostic" => diagnostic = true,
            "--all" => all = true,
            "--epoch" => epoch = Some(args.first().ok_or("--epoch needs a number")?.parse().map_err(|_| "--epoch needs a number")?),
            "--network" => {
                network = match args.first().map(String::as_str) {
                    Some("main") => Network::MainNet,
                    Some("test") => Network::TestNet,
                    Some("local") => Network::LocalNet,
                    _ => return Err("--network needs main, test or local".into()),
                }
            }
            // A spend flag given twice is refused, never last-one-wins: `--city` decides the city a payment publishes.
            "--to" | "--amount" | "--city" => {
                let (slot, need) = match a.as_str() {
                    "--to" => (&mut to, "--to needs an address"),
                    "--amount" => (&mut amount, "--amount needs a number"),
                    _ => (&mut city_override, "--city needs an index"),
                };
                if slot.is_some() {
                    return Err(format!("{a} given twice"));
                }
                *slot = Some(args.first().ok_or(need)?.clone());
            }
            // ⭐ Story 22.15: the parts of an opening; each given twice is refused, never last-one-wins.
            "--commitment" | "--rseed" | "--stamp" => {
                let (slot, need) = match a.as_str() {
                    "--commitment" => (&mut commitment, "--commitment needs the commitment as 64 hex digits"),
                    "--rseed" => (&mut rseed, "--rseed needs the rseed as 64 hex digits"),
                    _ => (&mut stamp, "--stamp needs an epoch number"),
                };
                if slot.is_some() {
                    return Err(format!("{a} given twice"));
                }
                *slot = Some(args.first().ok_or(need)?.clone());
            }
            // `checkpoint clear --yes` reads its own.
            "--yes" if cmd.as_deref() != Some("checkpoint") => {
                if assume_yes {
                    return Err("--yes given twice".into());
                }
                assume_yes = true;
            }
            "--counts" => {
                if counts {
                    return Err("--counts given twice".into());
                }
                counts = true;
            }
            // Story 10.6: a node to ask whether the city this wallet would publish is announced for removal, or removed.
            "--node" => {
                if node.is_some() {
                    return Err("--node given twice".into());
                }
                // A missing value, or the next flag swallowed as the value, is refused: it would otherwise be read as a host name.
                match args.first() {
                    Some(v) if !v.starts_with("--") && !v.is_empty() => node = Some(v.clone()),
                    _ => return Err("--node needs host:port".into()),
                }
            }
            "--allow-plaintext" => allow_plaintext = true,
            // Story 21.24b (T18): the SHA-256 of the node's certificate; an https:// node address is accepted only with it.
            "--node-cert-sha256" => {
                if node_cert_sha256.is_some() {
                    return Err("--node-cert-sha256 given twice".into());
                }
                match args.first() {
                    Some(v) if !v.starts_with("--") && !v.is_empty() => node_cert_sha256 = Some(v.clone()),
                    _ => return Err("--node-cert-sha256 needs the certificate's SHA-256 as 64 hex characters".into()),
                }
            }
            // Story 21.24b: the node's basic username and password, one line `username:password`, in a file the user names (or in AGC_NODE_AUTH): never an argument.
            "--node-auth-file" => {
                if node_auth_file.is_some() {
                    return Err("--node-auth-file given twice".into());
                }
                match args.first() {
                    Some(v) if !v.starts_with("--") && !v.is_empty() => node_auth_file = Some(v.clone()),
                    _ => return Err("--node-auth-file needs a file holding username:password".into()),
                }
            }
            // Story 21.5: build the payment although the node says its city is removed.
            wallet::words::DESPITE_NODE_CLAIM => despite_node_claim = true,
            // Story 22.8: a spend flag given twice is refused, as `--city` is.
            "--prefer-age-zero" | "--publish-my-city" => {
                let flag = if a == "--prefer-age-zero" { &mut prefer_age_zero } else { &mut publish_my_city };
                if *flag {
                    return Err(format!("{a} given twice"));
                }
                *flag = true;
            },
            // Story 22.14: the details of `send` and `award-pk` come from standard input, after the passphrase, not from arguments.
            "--details-stdin" => {
                if details_stdin {
                    return Err("--details-stdin given twice".into());
                }
                details_stdin = true;
            },
            // Story 18.4: the first block `rescan` forgets and reads again (default: all of them).
            "--from" => {
                if from.is_some() {
                    return Err("--from given twice".into());
                }
                from = Some(args.first().ok_or("--from needs a block height")?.parse().map_err(|_| "--from needs a block height (a whole number)")?);
            },
            "--max-payers" => {
                if max_payers.is_some() {
                    return Err("--max-payers given twice".into());
                }
                let range = wallet::pair_state::MAX_IDLE_PAIRS..=wallet::pair_state::MAX_IDLE_PAIRS_LIMIT;
                max_payers = Some(args.first().and_then(|v| v.parse::<usize>().ok()).filter(|n| range.contains(n)).ok_or_else(wallet::words::max_payers_range)?);
            },
            // ⭐ Story 22.12: how many one-time coinbase keys `coinbase-keys` writes.
            "--count" => {
                if count.is_some() {
                    return Err("--count given twice".into());
                }
                count = Some(args.first().ok_or("--count needs a number of blocks")?.parse().map_err(|_| "--count needs a number of blocks (a whole number)")?);
            },
            // ⭐ Story 22.9: widens the bucket a scan's start is rounded down to. Given twice is refused, never last-one-wins; not stored.
            "--scan-bucket" => {
                if scan_bucket.is_some() {
                    return Err("--scan-bucket given twice".into());
                }
                scan_bucket = Some(wallet::grpc::parse_scan_bucket(args.first().ok_or("--scan-bucket needs a number of blocks")?)?);
            },
            // Story 16.6: a second node of the user's choosing, to cross-check the first. Never defaulted.
            "--second-node" => {
                if second_node.is_some() {
                    return Err("--second-node given twice".into());
                }
                match args.first() {
                    Some(v) if !v.starts_with("--") && !v.is_empty() => second_node = Some(v.clone()),
                    _ => return Err("--second-node needs host:port".into()),
                }
            },
            "--c" => {
                if award_c.is_some() {
                    return Err("--c given twice".into());
                }
                award_c = Some(args.first().ok_or("--c needs the award code as 64 hex characters")?.clone());
            }
            "create" | "restore" | "list" | "address" | "city" | "send" | "award-pk" | "sweep" | "scan" | "rescan" | "submit" | "status" | "abandon" | "sent" | "receipt" | "check-receipt" | "compare-archive" | "import-note" | "foundation-pk" | "coinbase-keys" | "checkpoint" | "check-blocks" if cmd.is_none() => cmd = Some(a.clone()),
            _ if matches!(cmd.as_deref(), Some("city" | "submit" | "abandon" | "receipt" | "check-receipt" | "checkpoint")) => rest.push(a.clone()),
            _ => return Err(format!("unknown argument {a:?}; commands: create, restore, list, address, city, send, scan, rescan, import-note, submit, status, abandon, sent, receipt, check-receipt, compare-archive, award-pk, foundation-pk, coinbase-keys, checkpoint, sweep, check-blocks")),
        }
        if matches!(a.as_str(), "--wallet" | "--epoch" | "--network" | "--to" | "--amount" | "--city" | "--c" | "--commitment" | "--rseed" | "--stamp" | "--node" | "--second-node" | "--from" | "--max-payers" | "--count" | "--scan-bucket" | "--node-cert-sha256" | "--node-auth-file") {
            args.remove(0);
        }
    }
    if details_stdin && !matches!(cmd.as_deref(), Some("send" | "award-pk")) {
        return Err("--details-stdin applies only to send and award-pk".into());
    }
    if details_stdin {
        let given = if cmd.as_deref() == Some("send") { to.is_some() || amount.is_some() || city_override.is_some() } else { award_c.is_some() };
        if given {
            return Err(wallet::words::details_args_refused(cmd.as_deref().unwrap_or("send")));
        }
    }
    let importing = cmd.as_deref() == Some("import-note");
    // `check-blocks` has its own `--to`: a block height, judged before the passphrase is asked for.
    let last_block = match to.take_if(|_| cmd.as_deref() == Some("check-blocks")) {
        Some(t) => Some(t.parse::<u64>().map_err(|_| "--to needs a block height (a whole number)")?),
        None => None,
    };
    if cmd.as_deref() != Some("send") && (to.is_some() || city_override.is_some() || (amount.is_some() && !importing)) {
        return Err("--to, --amount and --city apply only to send (--amount also to import-note)".into());
    }
    if !importing && (commitment.is_some() || rseed.is_some() || stamp.is_some()) {
        return Err("--commitment, --rseed and --stamp apply only to import-note".into());
    }
    if counts && !matches!(cmd.as_deref(), Some("scan" | "rescan")) {
        return Err("--counts applies only to scan and rescan".into());
    }
    if !matches!(cmd.as_deref(), Some("send" | "city" | "scan" | "rescan" | "sweep" | "submit" | "status" | "receipt" | "check-receipt" | "compare-archive" | "check-blocks")) && node.is_some() {
        return Err("--node applies only to send, scan, rescan, sweep, submit, status, receipt, check-receipt, compare-archive and city show (and city set), and to check-blocks".into());
    }
    if (prefer_age_zero || publish_my_city) && cmd.as_deref() != Some("send") {
        return Err("--prefer-age-zero and --publish-my-city apply only to send".into());
    }
    if assume_yes && !matches!(cmd.as_deref(), Some("send" | "sweep")) {
        return Err("--yes applies only to send and sweep".into());
    }
    if despite_node_claim && !matches!(cmd.as_deref(), Some("send" | "sweep")) {
        return Err("--despite-node-claim applies only to send and sweep".into());
    }
    if from.is_some() && !matches!(cmd.as_deref(), Some("rescan" | "coinbase-keys" | "check-blocks")) {
        return Err("--from applies only to rescan and coinbase-keys, and to check-blocks".into());
    }
    if max_payers.is_some() && cmd.as_deref() != Some("rescan") {
        return Err("--max-payers applies only to rescan".into());
    }
    if max_payers.is_some() && from.is_some_and(|f| f > 1) {
        return Err(wallet::words::MAX_PAYERS_NEEDS_THE_START.into());
    }
    if count.is_some() && cmd.as_deref() != Some("coinbase-keys") {
        return Err("--count applies only to coinbase-keys".into());
    }
    if scan_bucket.is_some() && !matches!(cmd.as_deref(), Some("scan" | "rescan" | "send" | "sweep")) {
        return Err("--scan-bucket applies only to scan, rescan, send and sweep".into());
    }
    let bucket = scan_bucket.unwrap_or(0);
    if second_node.is_some() && !matches!(cmd.as_deref(), Some("status" | "scan" | "check-receipt" | "compare-archive")) {
        return Err("--second-node applies only to status, scan, check-receipt and compare-archive".into());
    }
    if allow_plaintext && node.is_none() {
        return Err("--allow-plaintext only means something with --node".into());
    }
    set_node_tls(node.is_some(), allow_plaintext, node_cert_sha256.as_deref(), node_auth_file.as_deref())?;
    // Story 16.6: the wallet cannot see who runs a node, so it refuses the one case it can see: the same address twice.
    if let (Some(a), Some(b)) = (&node, &second_node) {
        // Story 21.23: the addresses are RESOLVED and compared as endpoints, not as spellings; the same endpoint is refused here, before anything is opened.
        // The "one machine" line, if any, is printed once, by `say_pair` (which repeats this check); here only a refusal matters.
        wallet::twonodes::check_addresses(a, b)?;
    }
    if cmd.as_deref() == Some("abandon") && rest.len() != 1 {
        return Err("usage: agc-wallet abandon FILE   (a payment in outbox/ or outbox/refused/ that no block holds)".into());
    }
    if cmd.as_deref() == Some("receipt") && rest.len() != 1 {
        return Err("usage: agc-wallet receipt PAYMENT [--node HOST:PORT]   (PAYMENT is the name `sent` shows; writes PAYMENT.agcreceipt beside the wallet file; --node is asked only if the wallet holds no evidence, and that names the payment to it)".into());
    }
    if cmd.as_deref() == Some("check-receipt") && rest.len() != 1 {
        return Err("usage: agc-wallet check-receipt FILE --node HOST:PORT [--second-node HOST:PORT]".into());
    }
    if cmd.as_deref() == Some("compare-archive") && (node.is_none() || second_node.is_none()) {
        return Err("usage: agc-wallet compare-archive --node HOST:PORT --second-node HOST:PORT   (two different nodes of your choosing; neither is sent a payment)".into());
    }
    if cmd.as_deref() == Some("submit") && rest.len() != 1 {
        return Err("usage: agc-wallet submit FILE --node HOST:PORT".into());
    }
    if node.is_some() && cmd.as_deref() == Some("city") && rest.as_slice() != ["show".to_string()] && !(rest.len() > 1 && rest[0] == "set") {
        return Err("--node applies only to `city show` and `city set INDEX|NAME`".into());
    }
    if cmd.as_deref() != Some("award-pk") && award_c.is_some() {
        return Err("--c applies only to award-pk".into());
    }
    // A linked wallet file is followed here, once, so that the outbox, the archive and the checkpoint record are the ones beside the file the store writes.
    let named = path;
    let path = wallet::store::resolve_path(&named);
    if path != named {
        wallet::route::check_left_beside_link(&named, &path)?;
    }
    let mut io = Io { stdin: Box::leak(Box::new(std::io::stdin())).lock(), pass_from_stdin };
    match cmd.as_deref() {
        Some("create") => create(&mut io, &path, network),
        Some("restore") => restore(&mut io, &path, network),
        Some("list") => list(&mut io, &path, diagnostic, all, epoch, network),
        Some("address") => address_cmd(&mut io, &path, network),
        Some("city") => city_cmd(&mut io, &path, &rest, node.as_deref(), allow_plaintext),
        Some("send") => send(&mut io, &path, to, amount, city_override, epoch, network, node.as_deref(), allow_plaintext, despite_node_claim, prefer_age_zero, publish_my_city, details_stdin, bucket, assume_yes),
        Some("scan") => scan_cmd(&mut io, &path, node.as_deref(), second_node.as_deref(), allow_plaintext, network, bucket, counts),
        Some("check-blocks") => check_blocks_cmd(&mut io, &path, node.as_deref(), from, last_block, allow_plaintext, network),
        Some("rescan") => rescan_cmd(&mut io, &path, node.as_deref(), from, max_payers, allow_plaintext, network, bucket, counts),
        Some("import-note") => import_note(&mut io, &path, network, commitment.as_deref(), amount.as_deref(), rseed.as_deref(), stamp.as_deref()),
        Some("submit") => submit_cmd(&mut io, &path, &rest[0], node.as_deref(), allow_plaintext),
        Some("abandon") => abandon_cmd(&mut io, &path, &rest),
        Some("status") => status_cmd(&mut io, &path, network, node.as_deref(), second_node.as_deref(), allow_plaintext),
        Some("sent") => sent_cmd(&mut io, &path),
        Some("receipt") => receipt_cmd(&mut io, &path, &rest[0], node.as_deref(), allow_plaintext),
        Some("check-receipt") => check_receipt_cmd(&rest[0], node.as_deref(), second_node.as_deref(), allow_plaintext),
        Some("compare-archive") => compare_archive_cmd(&mut io, &path, network, node.as_deref(), second_node.as_deref(), allow_plaintext),
        Some("award-pk") => award_pk(&mut io, &path, award_c, network, details_stdin),
        Some("foundation-pk") => foundation_pk(&mut io, &path, network),
        Some("coinbase-keys") => coinbase_keys(&mut io, &path, network, from, count),
        Some("sweep") => sweep(&mut io, &path, epoch, network, node.as_deref(), allow_plaintext, despite_node_claim, bucket, assume_yes),
        Some("checkpoint") => checkpoint_cmd(&mut io, &path, network, &rest),
        _ => Err("usage: agc-wallet [--wallet FILE] [--passphrase-stdin] create | restore | list [--diagnostic] [--all] [--epoch N] [--network main|test|local] | address | city show [--node HOST:PORT]|search TEXT|set INDEX|NAME [COUNTRY] [--node HOST:PORT] | scan --node HOST:PORT [--scan-bucket BLOCKS] [--counts] | check-blocks --node HOST:PORT [--from H] [--to H] (looks for a payment a node kept scan from finding; changes nothing; no proof of work is checked) | rescan --node HOST:PORT [--from H] [--max-payers N] [--scan-bucket BLOCKS] [--counts] | import-note --commitment HEX --amount N --rseed HEX --stamp E [--network main|test|local] | send --to ADDRESS --amount N --node HOST:PORT [--city INDEX] [--despite-node-claim] [--prefer-age-zero] [--publish-my-city] [--scan-bucket BLOCKS] [--yes] | send --details-stdin --node HOST:PORT (to, amount and city from standard input after the passphrase; an argument stays visible to other users while the command runs) | submit FILE --node HOST:PORT | status --node HOST:PORT [--second-node HOST:PORT] | abandon FILE | sent | receipt PAYMENT [--node HOST:PORT] | check-receipt FILE --node HOST:PORT [--second-node HOST:PORT] | compare-archive --node HOST:PORT --second-node HOST:PORT | award-pk --c HEX | award-pk --details-stdin | foundation-pk | coinbase-keys --from H --count N [--network main|test|local] | checkpoint add FILE | checkpoint show | checkpoint clear --yes | sweep --node HOST:PORT [--epoch N] [--despite-node-claim] [--scan-bucket BLOCKS] [--yes]. send and sweep show what they will pay before they prove it; at a terminal they then wait for a typed yes, which --yes gives".into()),
    }
}

fn unlock(io: &mut Io, path: &PathBuf) -> Result<Store, String> {
    let pass = io.passphrase("Passphrase: ")?;
    Store::open(path, pass.as_str()).map_err(|e: StoreError| e.to_string())
}

/// [`unlock`] for a command that derives a key or acts on a network: the file's own network and no other (D-902).
fn unlock_for(io: &mut Io, path: &PathBuf, network: Network) -> Result<Store, String> {
    let store = unlock(io, path)?;
    store.require_network(network).map_err(|e| e.to_string())?;
    Ok(store)
}

/// **Story 28.9:** a file whose note tree starts from another genesis than this program's holds the record of a chain that is gone. Nothing of it is shown or
/// used; the one command to run is named. `scan`'s own refusal (`ScanError::OtherLaunch`) is the same fact, without the file's path.
fn refuse_other_genesis(store: &Store, path: &std::path::Path, node: Option<&str>) -> Result<(), String> {
    let Ok(network) = store.network() else { return Ok(()) };
    if store.tree_starts_from_another_leaf(&agc_constants::agc_network_leaf(network)) {
        return Err(wallet::words::other_genesis_wallet(network, path, node));
    }
    Ok(())
}

/// The keys of this wallet file: its seed, on its own network.
fn keys_of(store: &Store, h: &mut Hasher) -> Result<Keys, String> {
    let entropy = store.entropy().map_err(|e| e.to_string())?;
    Keys::from_entropy(&entropy, store.network().map_err(|e| e.to_string())?, h).map_err(|e| e.to_string())
}

/// `address` (D-902): derived again from the seed for the file's network, never the stored text under another network's version byte.
fn address_cmd(io: &mut Io, path: &PathBuf, network: Network) -> Result<(), String> {
    let store = unlock_for(io, path, network)?;
    let mut h = Hasher::new().map_err(|e| e.to_string())?;
    let keys = keys_of(&store, &mut h)?;
    if *keys.address() != store.address().map_err(|e| e.to_string())? {
        return Err("The address in this wallet file is not the one its seed gives. Nothing was changed; restore from your seed into a new file.".into());
    }
    let address = keys.pair_address().to_text(network);
    println!("{address}\nNetwork: {} (this wallet file is for that network only)", wallet::keys::network_name(network));
    println!("{}", wallet::words::fingerprint_lines(&address));
    Ok(())
}

/// **Story 21.24b:** the pin and the node's credentials, read once and held for the process (`wallet::pinned_tls`). The credentials come from the file named by
/// `--node-auth-file` or from the variable `AGC_NODE_AUTH` (`username:password`), never from an argument (`ps` shows arguments), and are accepted only
/// with a pin: they are sent over a pinned TLS channel and over nothing else.
fn set_node_tls(have_node: bool, allow_plaintext: bool, pin: Option<&str>, auth_file: Option<&str>) -> Result<(), String> {
    let env_auth = std::env::var("AGC_NODE_AUTH").ok().filter(|v| !v.is_empty());
    let wants_auth = auth_file.is_some() || (env_auth.is_some() && have_node);
    let Some(pin) = pin else {
        return if wants_auth { Err(wallet::words::AUTH_NEEDS_PIN.into()) } else { Ok(()) };
    };
    if !have_node {
        return Err("--node-cert-sha256 only means something with --node".into());
    }
    if allow_plaintext {
        return Err(wallet::words::PIN_AND_PLAINTEXT.into());
    }
    let pin = wallet::pinned_tls::parse_pin(pin)?;
    let auth = match auth_file {
        Some(file) => {
            let text = std::fs::read_to_string(file).map_err(|e| format!("cannot read --node-auth-file {file:?}: {e}"))?;
            Some(zeroize::Zeroizing::new(text.trim_end_matches(['\r', '\n']).to_string()))
        }
        None => env_auth.map(zeroize::Zeroizing::new),
    };
    let tls = wallet::pinned_tls::PinnedTls::new(pin, auth.as_deref().map(String::as_str))?;
    wallet::pinned_tls::set_node_tls(tls)
}

fn city_cmd(io: &mut Io, path: &PathBuf, rest: &[String], node: Option<&str>, allow_plaintext: bool) -> Result<(), String> {
    // A roster that fails its hash offers nothing: every subcommand stops here.
    let roster = Roster::embedded().map_err(|e| e.to_string())?;
    let args: Vec<&str> = rest.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["search", q @ ..] if !q.is_empty() => {
            let hits = roster.search(&q.join(" "));
            for c in hits.iter().take(25) {
                println!("{}", c.describe());
            }
            if hits.is_empty() {
                println!("No city on the roster matches that. Only roster cities can be chosen.");
            } else if hits.len() > 25 {
                println!("{} more; narrow the search.", hits.len() - 25);
            }
            Ok(())
        }
        ["show"] => {
            let s = unlock(io, path)?;
            match s.default_city() {
                None => println!("No city chosen yet. Coins you hold still lose value each month; until you choose, the wallet will ask you which city to send it to when you spend."),
                Some(i) => {
                    println!("Your default city: {}", roster.get(i).map_err(|e| e.to_string())?.describe());
                    println!("{}", city::ZONE_FIXED);
                    if let Some(node) = node {
                        say_default_city(node, i, allow_plaintext);
                    }
                }
            }
            Ok(())
        }
        ["set", target @ ..] if !target.is_empty() => {
            // All digits is an index, however large: `city set 99999999999` is out of range, not an unknown name.
            let index = if target[0].bytes().all(|b| b.is_ascii_digit()) {
                if target.len() != 1 {
                    return Err("an index names one city; give it alone, without a country".into());
                }
                target[0].parse::<u32>().unwrap_or(u32::MAX)
            } else {
                set_by_name(&roster, target)?
            };
            let c = roster.get(index).map_err(|e| e.to_string())?;
            let mut s = unlock(io, path)?;
            let replacing = s.default_city().is_some_and(|old| old != index);
            s.set_default_city(index).map_err(|e| e.to_string())?;
            println!("Default city set to {}.", c.describe());
            for w in c.default_warnings(replacing) {
                println!("\n{w}");
            }
            // Story 21.5: the same words as `city show`. The default is set whatever the node says: its claim does not choose the user's city.
            if let Some(node) = node {
                println!();
                say_default_city(node, index, allow_plaintext);
            }
            Ok(())
        }
        _ => Err("usage: city show [--node HOST:PORT] | city search TEXT | city set INDEX [--node HOST:PORT] | city set NAME [COUNTRY] [--node HOST:PORT]".into()),
    }
}

/// Story 10.6: asks the node whether the default city is announced for removal, or removed, and says so with the way out. What a node says of a city is
/// its claim, and each sentence begins by saying so (Story 16.6, D-803 2d; Story 21.5).
fn say_default_city(node: &str, city: u32, allow_plaintext: bool) {
    match check_term(node, city, allow_plaintext) {
        Ok(notice) => match notice.message(node) {
            Some(m) => println!("{m}"),
            None => println!("{}", wallet::words::node_reports(node, "no removal announced for this city")),
        },
        // Distinct from "could not check": the node answered, and its answer is that this city is gone.
        Err(TermCheck::Refused(city::CityError::Removed { city, removed_epoch, in_force })) => {
            println!("{}", wallet::words::default_city_removed(node, city, removed_epoch, in_force))
        },
        Err(TermCheck::Refused(e)) => println!("{e}"),
        Err(TermCheck::Unavailable(why)) => println!("{}", wallet::words::default_city_not_checked(&why)),
    }
}

/// The term check of `send` and `sweep`, on the city the spend would publish: judges the node's ONE term answer (`term`, fetched once by [`fetch_term`]) and prints what
/// [`wallet::term::spend_verdict`] says. `Err` stops the spend with those words. A node that cannot be asked is said so, never read as "fine".
fn check_spend_city(node: &str, city: u32, term: &Result<wallet::term::TermView, String>, despite: bool, building: wallet::term::Building) -> Result<(), String> {
    let checked = match judge_term(city, term) {
        Ok(notice) => Ok(notice),
        Err(TermCheck::Refused(e)) => Err(e),
        Err(TermCheck::Unavailable(why)) => {
            println!("{}", wallet::words::spend_city_not_checked(&why));
            return Ok(());
        },
    };
    if let Some(said) = wallet::term::spend_verdict(node, checked, despite, building)? {
        println!("{said}");
    }
    Ok(())
}

/// `set NAME...`: the whole text as a name first (so `set New York` works unquoted), then every split into a name and a
/// country, so a country of several words narrows too (`set Birmingham United Kingdom`). An ambiguous name lists its
/// rows so the user can choose one by index; nothing is ever guessed. An unknown name is reported as typed.
fn set_by_name(roster: &Roster, target: &[&str]) -> Result<u32, String> {
    let mut tries = vec![(target.join(" "), None)];
    for k in 1..target.len() {
        tries.push((target[..k].join(" "), Some(target[k..].join(" "))));
    }
    for (name, country) in &tries {
        match roster.resolve_name(name, country.as_deref()) {
            Ok(i) => return Ok(i),
            Err(e @ city::CityError::Ambiguous { .. }) => {
                let rows: Vec<String> =
                    roster.named(name, country.as_deref()).iter().map(|c| format!("  {}", c.describe())).collect();
                return Err(format!("{e}:\n{}", rows.join("\n")));
            }
            Err(_) => {}
        }
    }
    Err(city::CityError::UnknownName(target.join(" ")).to_string())
}

fn mkdir(path: &PathBuf) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn create(io: &mut Io, path: &PathBuf, network: Network) -> Result<(), String> {
    if path.exists() {
        return Err(format!("A wallet already exists at {}. Nothing was changed.", path.display()));
    }
    println!("Your keys are created on this device and never leave it. No one, including AGC, can recover them for you.");
    println!("The passphrase protects the files on this device. It is not your recovery. Your seed is.");
    println!("{}", wallet::words::FIRST_RUN_TRUST);
    let pass = io.new_passphrase()?;
    let mut h = Hasher::new().map_err(|e| e.to_string())?;
    let (entropy, keys) = Keys::generate(network, &mut h).map_err(|e| e.to_string())?;
    let phrase = Keys::phrase(&entropy).map_err(|e| e.to_string())?;
    let words: Vec<&str> = phrase.split(' ').collect();
    println!("\nYour seed. It is shown once. Write it on paper and keep it off this device:\n");
    for (i, w) in words.iter().enumerate() {
        println!("{:>3}. {w}", i + 1);
    }
    println!("\nIf you lose this device and your seed, your coins are gone. AGC cannot help, because AGC never had your keys.\n");
    let mut confirmed = false;
    'ask: loop {
        let mut pos: Vec<usize> = (0..words.len()).collect();
        pos.shuffle(&mut rand::thread_rng());
        pos.truncate(3);
        pos.sort();
        let mut all_right = true;
        for p in &pos {
            let a = io.ask(&format!("Enter word {} (or type the acknowledgement to skip): ", p + 1))?;
            if a.trim() == ACK {
                println!("Backup not confirmed. Losing this device would lose your coins permanently.");
                break 'ask;
            }
            all_right &= a.trim().to_lowercase() == words[*p];
        }
        if all_right {
            confirmed = true;
            break;
        }
        println!("The backup was not confirmed. Try again with new positions. Nothing was created.");
    }
    mkdir(path)?;
    let store = Store::create(path, pass.as_str(), Kdf::DEFAULT, &entropy, network, keys.address(), confirmed).map_err(|e| e.to_string())?;
    println!("\nWallet created at {}.\nYour address: {} ({}; this wallet file is for that network only: pass --network {} with later commands)", store.path().display(), keys.pair_address().to_text(network), wallet::keys::network_name(network), wallet::keys::network_flag(network));
    println!("{}", wallet::words::fingerprint_lines(&keys.pair_address().to_text(network)));
    println!("No city chosen yet. Coins you hold still lose value each month; until you choose, the wallet will ask you which city to send it to when you spend.");
    Ok(())
}

fn restore(io: &mut Io, path: &PathBuf, network: Network) -> Result<(), String> {
    if path.exists() {
        return Err(format!("A wallet already exists at {}. Nothing was changed.", path.display()));
    }
    let phrase = Zeroizing::new(if io.pass_from_stdin {
        io.ask("Enter your seed (words separated by spaces): ")?
    } else {
        rpassword::prompt_password("Enter your seed (words separated by spaces; not shown): ").map_err(|e| e.to_string())?
    });
    let mut h = Hasher::new().map_err(|e| e.to_string())?;
    let (entropy, keys) = Keys::from_phrase(&phrase, network, &mut h).map_err(|e| format!("{e}. Nothing was created."))?;
    let pass = io.new_passphrase()?;
    mkdir(path)?;
    // A phrase the user just typed from their backup is, by definition, backed up.
    let store = Store::create(path, pass.as_str(), Kdf::DEFAULT, &entropy, network, keys.address(), true).map_err(|e| e.to_string())?;
    println!("Wallet restored at {}.\nYour address: {} ({}; this wallet file is for that network only: pass --network {} with later commands)", store.path().display(), keys.pair_address().to_text(network), wallet::keys::network_name(network), wallet::keys::network_flag(network));
    println!("{}", wallet::words::fingerprint_lines(&keys.pair_address().to_text(network)));
    println!("To look for your coins on the chain, run: agc-wallet scan --node HOST:PORT. Until then this wallet lists nothing.");
    // Story 21.19: what comes back from the seed, what does not, and whose word the spent coins are.
    println!("{}", wallet::words::WHAT_A_RESTORE_BRINGS_BACK);
    // Story 16.6 (D-803 2a): the seed restores keys and notes, never the outbox or the archive. Say what is beside this wallet, or that nothing is.
    let (pending, archived) = wallet::status::payments_beside(path, Some(&store.local_key().map_err(|e| e.to_string())?))?;
    if pending.is_empty() && archived.is_empty() {
        println!("This wallet has no archive: payments sent from another device or before this restore are not listed here. The seed restores your keys and coins, not the record of payments.");
    } else {
        println!("Found beside this wallet: {} payment(s) waiting in the outbox and {} archived. They are kept, and `agc-wallet list` shows them after a scan.", pending.len(), archived.len());
    }
    Ok(())
}

/// Story 9.2 (DW-177): the listing, and the balance in it, count the notes this wallet can still spend: the held notes minus those whose
/// nullifier is recorded as spent. `--all` lists every held note, spent ones included.
fn list(io: &mut Io, path: &PathBuf, diagnostic: bool, all: bool, epoch: Option<u32>, network: Network) -> Result<(), String> {
    let store = unlock_for(io, path, network)?;
    refuse_other_genesis(&store, path, None)?;
    // Story 18.2 (DR-16): notes a payment in the outbox spends (waiting for a block, or mined and not yet deep enough to forget) are not coins this
    // balance counts; they are said apart, with their change pending until a block holds the payment and a scan finds it.
    let mut in_flight: Vec<wallet::note::Note> = Vec::new();
    let address_pk = {
        let mut h = Hasher::new().map_err(|e| e.to_string())?;
        keys_of(&store, &mut h)?.address().pk
    };
    let notes = if all {
        store.notes().map_err(|e| e.to_string())?
    } else {
        let mut h = Hasher::new().map_err(|e| e.to_string())?;
        let keys = keys_of(&store, &mut h)?;
        // An award note's nullifier is under its own key, so the address key cannot judge it: drop those and add the unspent ones back. ⭐ Story 22.12: so is a
        // coinbase's and a Foundation payment's: every note not under the address key is judged by its own key.
        let mut v: Vec<_> = store.unspent_notes(&mut h, keys.spend_key()).map_err(|e| e.to_string())?.into_iter().filter(|n| n.pk == address_pk).collect();
        v.extend(unspent_award_notes(&store, &mut h)?);
        let outbox = wallet::route::outbox_dir(path);
        let free = wallet::route::spendable(&store, &mut h, &keys, &outbox).map_err(|e| e.to_string())?;
        let mut free_notes: Vec<_> = free.notes.into_iter().filter(|n| n.pk == address_pk).collect();
        free_notes.extend(wallet::route::unspent_award_notes(&store, &mut h, &outbox).map_err(|e| e.to_string())?);
        in_flight = v.iter().filter(|n| !free_notes.contains(n)).cloned().collect();
        free_notes
    };
    let now = epoch.unwrap_or_else(|| view::epoch_of_height(network, store.last_scanned_height()));
    // ⭐ Story 21.21 (T5): the total names the last block this wallet scanned and the node that scan read from, and shows settled and arriving notes apart.
    let own_change: Vec<_> = store.sent_records().map_err(|e| e.to_string())?.into_iter().map(|r| r.change_commitment).collect();
    let marks: Vec<view::Mark> = notes.iter().map(|n| view::Mark { received: store.note_height(&n.commitment), own_change: own_change.contains(&n.commitment) }).collect();
    let rests = view::Rests { tip: store.last_scanned_height(), node: store.scanned_from().map(str::to_string) };
    print!("{}", view::listing_marked(&notes, now, &marks, Some(rests))?.render(diagnostic));
    // ⭐ Story 22.12 (T4): notes paid to a one-time key (a release, a block this wallet mined, a Foundation payment) are listed with the rest, and said apart.
    // With `--all` the listing holds spent notes too, so the count would tell the user to sweep notes already spent: said only for the unspent listing.
    let one_time = notes.iter().filter(|n| wallet::send::is_one_time(n, &address_pk)).count();
    if one_time > 0 && !all {
        println!("{one_time} of the notes above {} paid to a one-time key: sweep {} (`agc-wallet sweep --node HOST:PORT`). {} never picked for an ordinary payment.", if one_time == 1 { "is" } else { "are" }, if one_time == 1 { "it" } else { "them" }, if one_time == 1 { "It is" } else { "They are" });
    }
    if !in_flight.is_empty() {
        let l = view::listing(&in_flight, now)?;
        let total: u128 = l.rows.iter().map(|r| r.spendable).sum();
        println!("{}", wallet::words::outbox_not_counted(&view::agc(total), in_flight.len()));
    }
    // Story 21.10: each refused or unanswered payment holds its coin, and why it is still held is said.
    for (file, hold) in wallet::route::held(&store, &wallet::route::outbox_dir(path))? {
        println!("{}", wallet::words::held(&file, hold));
    }
    // ⭐ Story 22.15: imported openings no scanned block holds yet are neither counted nor spent; said here as `scan` says them.
    let pending_imports = store.pending_imports();
    if pending_imports > 0 {
        println!("{}", wallet::words::imports_pending(pending_imports));
    }
    // Story 21.22: notes held without a path are not coins this balance counts either; they are said apart, with the way to spend them. With `--all`, the
    // spent ones among them are in the figure, as in the listing above.
    let without_path = if all {
        store.notes_without_path().map_err(|e| e.to_string())?
    } else {
        let mut h = Hasher::new().map_err(|e| e.to_string())?;
        let keys = keys_of(&store, &mut h)?;
        store.unspent_without_path(&mut h, &spend_keys(&store, &keys)?).map_err(|e| e.to_string())?
    };
    if !without_path.is_empty() {
        let total: u128 = view::listing(&without_path, now)?.rows.iter().map(|r| r.spendable).sum();
        println!("{}", wallet::words::held_without_path(&view::agc(total), without_path.len(), wallet::store::MAX_PATHED_NOTES));
    }
    // Story 18.6 (DR-11): notes worth less than one payment's fee are kept, never deleted, and said apart from the balance.
    let (dust_count, dust_total) = store.dust_summary();
    if dust_count > 0 {
        let fee = wallet::send::fee_for_size(wallet::send::wire_size());
        println!("{}", wallet::words::dust_apart(&view::agc(dust_total), dust_count, &view::agc(u128::from(fee))));
        let now_spendable = store.dust_now_spendable(fee);
        if now_spendable > 0 {
            println!("{}", wallet::words::dust_now_worth_a_fee(now_spendable, wallet::store::MAX_PATHED_NOTES));
        }
    }
    // Story 16.6: the payments this wallet kept, so a restore over the same directory shows what survived.
    let local = store.local_key().map_err(|e| e.to_string())?;
    let (pending, archived) = wallet::status::payments_beside(path, Some(&local))?;
    if !pending.is_empty() || !archived.is_empty() {
        println!("{}", wallet::words::payment_files_beside(pending.len(), archived.len()));
        for p in &pending {
            println!("  waiting   {}", p.display());
        }
        // Story 21.9: what an archived payment is called rests on what the wallet's scan records of it NOW: a rollback or a rescan can have undone it.
        for a in &archived {
            let record = match wallet::seal::read_payment_file(&a.path, Some(&local)) {
                Ok(wallet::seal::Opened::Payment(w)) => wallet::inclusion::PaymentKey::of(&w).and_then(|k| store.payment_record(&k)),
                _ => None,
            };
            println!("  archived  {} ({})", a.path.display(), wallet::words::archived_state(&a.outcome, a.height, record.as_ref()));
            if let Some(note) = &a.note {
                println!("    {note}");
            }
        }
    }
    // Story 21.19: a wallet file scanned before this version may count a coin spent in those blocks, so the balance above says so.
    if store.spends_unread_through() > 0 {
        println!("{}", wallet::words::spends_unread(store.spends_unread_through()));
    }
    if !store.backup_confirmed() {
        println!("Your seed backup is not confirmed. Losing this device would lose your coins permanently.");
    }
    Ok(())
}

/// **Story 21.26a (DW-863): `sent`.** The record of every payment this wallet built, each with where its file is and what the wallet's own scan records
/// of it. It asks no node and changes nothing.
fn sent_cmd(io: &mut Io, path: &PathBuf) -> Result<(), String> {
    let store = unlock(io, path)?;
    refuse_other_genesis(&store, path, None)?;
    let records = store.sent_records().map_err(|e| e.to_string())?;
    let own = store.address().map_err(|e| e.to_string())?;
    let files = store.local_key().map_err(|e| e.to_string()).and_then(|k| wallet::inclusion::PaymentWatch::load(store.path(), &[], Some(&k)));
    println!("{}", wallet::words::SENT_LEAD);
    if records.is_empty() {
        println!("{}", wallet::words::SENT_NONE);
    }
    for r in &records {
        println!("{}", wallet::words::sent_entry(r, &view::agc(u128::from(r.paid.amount)), r.paid.recipient == own));
        match &files {
            Ok(w) => println!("  {}", wallet::words::sent_file(w.path_of(&r.key()))),
            Err(why) => println!("  {}", wallet::words::sent_files_unreadable(why)),
        }
        println!("  {}", wallet::words::sent_scan(store.payment_record(&r.key()).as_ref()));
    }
    match &files {
        Ok(w) => {
            let recorded: std::collections::HashSet<_> = records.iter().map(|r| r.key()).collect();
            let without = w.watched().filter(|k| !recorded.contains(k)).count();
            if without > 0 {
                println!("{}", wallet::words::sent_files_without_record(without));
            }
        },
        Err(why) => println!("{}", wallet::words::sent_files_not_counted(why)),
    }
    println!("{}", wallet::words::SENT_NOT_HERE);
    Ok(())
}

/// **Story 21.26b (D-835, E-2): `receipt PAYMENT [--node HOST:PORT]`.** Writes `PAYMENT.agcreceipt` beside the wallet file, never over a file that is there.
/// Refuses, by name, a payment this wallet has no record of, one its own scan never recorded in a block, and one it holds no evidence for when no node is named.
/// A node is asked only when the kept evidence is not enough, and only after every check that needs none.
fn receipt_cmd(io: &mut Io, path: &PathBuf, payment: &str, node: Option<&str>, allow_plaintext: bool) -> Result<(), String> {
    // The address is judged before the passphrase is asked for.
    let node = node
        .map(|n| wallet::grpc::GrpcTransport::new_with(n, allow_plaintext).map(|t| (wallet::words::your_node(n), t)).map_err(transport_text))
        .transpose()?;
    let store = unlock(io, path)?;
    refuse_other_genesis(&store, path, None)?;
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let file = dir.join(format!("{payment}.{}", wallet::receipt::EXTENSION));
    let mut asked = None;
    let r = match wallet::receipt::Receipt::look(&store, payment).map_err(|e| e.to_string())? {
        wallet::receipt::Found::Made(r) => {
            if node.is_some() {
                println!("{}", wallet::words::RECEIPT_ASKED_NOBODY);
            }
            *r
        },
        wallet::receipt::Found::Wanting { wanted, why } => {
            let Some((name, transport)) = &node else { return Err(why.to_string()) };
            wallet::receipt::refuse_existing(&file).map_err(|e| e.to_string())?;
            let wire = wanted.wire(&store).map_err(|e| e.to_string())?;
            println!("{}", wallet::words::receipt_asks(name, payment));
            asked = Some(name.as_str());
            wanted.ask(&wire, name, transport).map_err(|e| e.to_string())?
        },
    };
    wallet::receipt::write(&file, &r).map_err(|e| e.to_string())?;
    println!("{}", wallet::words::receipt_written(&file, &view::agc(u128::from(r.amount)), r.height, asked));
    println!("{}", wallet::words::RECEIPT_PROVES);
    println!("{}", wallet::words::RECEIPT_REVEALS);
    Ok(())
}

/// **Story 21.26b: `check-receipt FILE --node HOST:PORT [--second-node HOST:PORT]`.** Needs no wallet and no passphrase: anyone can check it. The file is read
/// strictly, the commitment recomputed from the opening, and the block asked of the node(s) the CHECKER names.
fn check_receipt_cmd(file: &str, node: Option<&str>, second: Option<&str>, allow_plaintext: bool) -> Result<(), String> {
    let node = node.ok_or("check-receipt needs --node HOST:PORT (a node of your choosing: the receipt's maker's node is not asked)")?;
    let r = wallet::receipt::Receipt::read(std::path::Path::new(file)).map_err(|e| e.to_string())?;
    // `--node-cert-sha256` and `--node-auth-file` were set process-wide by `set_node_tls` before this command ran, and `new_with` reads them, as for every node command.
    if let Some(b) = second {
        wallet::twonodes::check_addresses(node, b)?;
    }
    let first = wallet::grpc::GrpcTransport::new_with(node, allow_plaintext).map_err(transport_text)?.with_network(r.network);
    let other = second
        .map(|n| wallet::grpc::GrpcTransport::new_with(n, allow_plaintext).map(|t| t.with_network(r.network)).map_err(transport_text))
        .transpose()?;
    say_pair(node, &first, second, other.as_ref())?;
    let (n1, n2) = (wallet::words::your_node(node), second.map(wallet::words::your_second_node));
    let mut asked = vec![wallet::receipt::Asked { name: &n1, transport: &first }];
    if let (Some(name), Some(t)) = (n2.as_deref(), other.as_ref()) {
        asked.push(wallet::receipt::Asked { name, transport: t });
    }
    let c = wallet::receipt::check(&r, &asked).map_err(|e| e.to_string())?;
    println!("{}", wallet::words::receipt_checked(&view::agc(u128::from(r.amount)), &hex(&r.pk), c.height, &hex(&c.block_hash), c.leaf_index, &c.nodes));
    println!("{}", wallet::words::RECEIPT_PROVES);
    println!("{}", wallet::words::RECEIPT_REVEALS);
    Ok(())
}

/// **Story 21.11: `compare-archive --node HOST:PORT --second-node HOST:PORT`.** Takes the heights of the blocks the archived payments are in, chooses a range
/// that covers them and a margin (`wallet::compare`), and compares the two nodes' block hashes and note roots over it. Neither node is sent a payment.
fn compare_archive_cmd(io: &mut Io, path: &PathBuf, network: Network, node: Option<&str>, second: Option<&str>, allow_plaintext: bool) -> Result<(), String> {
    let (node, second) = (node.ok_or("compare-archive needs --node HOST:PORT")?, second.ok_or("compare-archive needs --second-node HOST:PORT")?);
    wallet::twonodes::check_addresses(node, second)?;
    // Both addresses are judged before the passphrase is asked for or anything is read.
    let a = wallet::grpc::GrpcTransport::new_with(node, allow_plaintext).map_err(transport_text)?.with_network(network);
    let b = wallet::grpc::GrpcTransport::new_with(second, allow_plaintext).map_err(transport_text)?.with_network(network);
    say_pair(node, &a, Some(second), Some(&b))?;
    let store = unlock_for(io, path, network)?;
    let (_, archived) = wallet::status::payments_beside(path, Some(&store.local_key().map_err(|e| e.to_string())?))?;
    let heights: Vec<u64> = archived.iter().filter_map(|x| x.height).collect();
    let (start, end) = wallet::compare::chosen_range(&heights).ok_or_else(|| wallet::compare::CompareError::NothingArchived.to_string())?;
    if end.saturating_sub(start) > wallet::compare::MAX_COMPARE_BLOCKS {
        return Err(wallet::compare::CompareError::TooWide { blocks: end - start }.to_string());
    }
    let unplaced = archived.len() - heights.len();
    if unplaced > 0 {
        println!("{unplaced} archived payment(s) have no recorded block, so their blocks are not in the range below.");
    }
    let (n1, n2) = (wallet::words::your_node(node), wallet::words::your_second_node(second));
    println!("{}", wallet::words::compare_asked(&n1, &n2, start, end));
    let r = wallet::compare::compare((&n1, &a), (&n2, &b), network, start, end).map_err(|e| e.to_string())?;
    if r.compared == 0 && r.first_difference.is_none() {
        return Err(format!("Nothing was compared: {n1} served up to block {} and {n2} up to block {}, and no block of the range {}..{} was served by both. This is not agreement.", r.served_to.0, r.served_to.1, r.start, r.end));
    }
    println!("{}", wallet::words::compare_served_to(&n1, r.served_to.0, &n2, r.served_to.1));
    match &r.first_difference {
        None => println!("{}", wallet::words::compare_agreed(&n1, &n2, r.compared, r.start, r.end)),
        Some(d) => println!("{}", wallet::words::compare_differs(&n1, &n2, d)),
    }
    Ok(())
}

/// **Story 21.23: the checks made on a pair of nodes before the second is used.** The addresses were resolved and compared (`check_addresses`); here the nodes'
/// own identity keys are compared and what the checks cannot show is said. A refusal (the same key) is an error. Nothing about a payment is sent: `Identify` is
/// an empty request.
fn say_pair(node: &str, first: &wallet::grpc::GrpcTransport, second: Option<&str>, other: Option<&wallet::grpc::GrpcTransport>) -> Result<(), String> {
    if let (Some(second), Some(other)) = (second, other) {
        for line in wallet::twonodes::check_pair((node, first), (second, other), &wallet::grpc::system_resolver)? {
            println!("{line}");
        }
    }
    Ok(())
}

/// A transport error as the user reads it: the reason itself, never its debug form.
fn transport_text(e: wallet::submit::TransportError) -> String {
    use wallet::submit::TransportError as T;
    match e {
        T::Rejected(s) | T::Unreachable(s) | T::Malformed(s) | T::Protocol(s) => s,
    }
}

/// `scan --node HOST:PORT [--second-node HOST:PORT]`: brings the store to the node's tip and prints what was found, in the scan's own plain words, naming the node
/// it scanned. ⭐ Story 16.6: a node can omit outputs and the wallet cannot see what it was not shown, so with `--second-node` the second node is scanned into a
/// COPY of the wallet file (which is then removed) and the two are compared; the wallet itself only ever takes the first node's word.
fn scan_cmd(io: &mut Io, path: &PathBuf, node: Option<&str>, second: Option<&str>, allow_plaintext: bool, network: Network, bucket: u64, counts: bool) -> Result<(), String> {
    let node = node.ok_or("scan needs --node HOST:PORT")?;
    let pass = io.passphrase("Passphrase: ")?;
    let mut store = Store::open(path, pass.as_str()).map_err(|e: StoreError| e.to_string())?;
    store.require_network(network).map_err(|e| e.to_string())?;
    refuse_other_genesis(&store, path, Some(node))?;
    let mut h = Hasher::new().map_err(|e| e.to_string())?;
    let keys = keys_of(&store, &mut h)?;
    // The second node's address is judged BEFORE anything is scanned: a plaintext address beyond this machine is refused without a connection to either node.
    if let Some(second) = second {
        wallet::grpc::GrpcTransport::new_with(second, allow_plaintext).map_err(transport_text)?;
    }
    // The second node is scanned from the SAME starting point as the first: a copy of the wallet file taken before either scan. It is removed when `copy` is
    // dropped, however this command returns; if the process is killed, by the next command that opens the wallet (Story 21.22).
    let copy = second.map(|_| store.second_scan_copy()).transpose().map_err(|e| e.to_string())?;
    let stats = scan_first(node, allow_plaintext, network, &mut store, &keys, &mut h, bucket)?;
    let (Some(second), Some(mut copy)) = (second, copy) else {
        scan_tail(&store, &stats, counts);
        return Ok(());
    };
    let mine = held_total(&store, &mut h, &keys)?;
    let (count, value) = {
        let mut other = copy.open(pass.as_str()).map_err(|e: StoreError| e.to_string())?;
        // Story 21.31: the copy's scan is held to the founder checkpoint beside THIS wallet file (never written by it).
        wallet::route::scan_node_copy(second, allow_plaintext, network, &mut other, &keys, &mut h, bucket, path).map_err(|e| format!("{} could not be scanned: {e}", wallet::words::your_second_node(second)))?;
        held_total(&other, &mut h, &keys)?
    };
    drop(copy);
    println!("{}", wallet::words::scan_comparison(node, mine, second, (count, value)));
    // Story 21.23: not only the count and the sum: the tip, the block hash and the note root of both nodes at a common height, by the header windows at their tip.
    let a = wallet::grpc::GrpcTransport::new_with(node, allow_plaintext).map_err(transport_text)?.with_network(network);
    let b = wallet::grpc::GrpcTransport::new_with(second, allow_plaintext).map_err(transport_text)?.with_network(network);
    say_pair(node, &a, Some(second), Some(&b))?;
    for line in wallet::twonodes::comparison_lines((node, &a), (second, &b), network) {
        println!("{line}");
    }
    // Story 21.31: the second node's founder checkpoint, asked once, beside the one this wallet holds; nothing of it is taken.
    let founder_keys = wallet::founder::FounderKeys::for_network(network);
    println!("{}", wallet::founder::second_node_line(&wallet::founder::Held::load(path, &founder_keys), &founder_keys, &wallet::words::your_second_node(second), b.founder_checkpoint()));
    scan_tail(&store, &stats, counts);
    Ok(())
}

/// **Story 18.4: `rescan --node HOST:PORT [--from H]`.** Forgets every block from `H` up (default: all of them), with the notes found in them, the note tree above
/// them, the spend marks those blocks showed (Story 21.19: the scan learns them again) and every "superseded" mark, then scans the user's node again. ⛔ Never
/// touched: the seed, the award keys, the default city, the FIRM spent marks of a wallet file from before Story 21.19, the outbox and the archive. The node's
/// address is judged before anything is forgotten.
#[allow(clippy::too_many_arguments)]
fn rescan_cmd(io: &mut Io, path: &PathBuf, node: Option<&str>, from: Option<u64>, max_payers: Option<usize>, allow_plaintext: bool, network: Network, bucket: u64, counts: bool) -> Result<(), String> {
    let node = node.ok_or("rescan needs --node HOST:PORT")?;
    wallet::grpc::GrpcTransport::new_with(node, allow_plaintext).map_err(transport_text)?;
    let mut store = unlock_for(io, path, network)?;
    let mut h = Hasher::new().map_err(|e| e.to_string())?;
    let keys = keys_of(&store, &mut h)?;
    // A start above the next block to scan forgets nothing: said plainly, and nothing is touched.
    if let Some(f) = from.filter(|f| *f > store.last_scanned_height().saturating_add(1)) {
        return Err(format!(
            "Nothing was forgotten: this wallet has scanned up to block {}, which is below block {f}. Nothing was changed; your seed, award keys and outbox are untouched. Use `rescan --from {}` or lower, or `scan`.",
            store.last_scanned_height(),
            store.last_scanned_height().saturating_add(1)
        ));
    }
    // Story 21.22: first record which notes are spent (the store cannot work out a nullifier), so that, found again, they take no path from an unspent note.
    wallet::route::drop_spent_paths(&mut store, &mut h, &keys).map_err(|e| wallet::words::rescan_not_started(&e.to_string()))?;
    // Story 21.9: what the wallet counts of its own payments before it forgets anything, so that a record the scan does not find again is said.
    let local = store.local_key().map_err(|e| wallet::words::rescan_not_started(&e.to_string()))?;
    let payments = wallet::inclusion::PaymentWatch::load(store.path(), &[], Some(&local)).map_err(|e| wallet::words::rescan_not_started(&e))?;
    let counted = wallet::inclusion::counted(&store, &payments);
    // Saved before anything is forgotten: a scan that stops halfway is finished by `scan`, which must keep to the same bound.
    if let Some(max) = max_payers {
        store.set_max_payers(max).map_err(|e| wallet::words::rescan_not_started(&e.to_string()))?;
        println!("{}", wallet::words::max_payers_set(max));
    }
    let dropped = store.rescan(from.unwrap_or(0)).map_err(|e| e.to_string())?;
    println!(
        "Forgot what was scanned from block {} up ({} note(s)){}. Kept: your seed, your award keys, your outbox and archive.",
        dropped.from,
        dropped.notes_removed,
        if dropped.superseded_cleared > 0 {
            format!(" and {} \"a different payment was mined\" mark(s), which rested on a node's word", dropped.superseded_cleared)
        } else {
            String::new()
        }
    );
    // Only the records `rescan` itself forgot: the scan below says what it undoes.
    let forgotten: std::collections::BTreeMap<_, _> = counted.into_iter().filter(|(_, (key, _))| store.payment_record(key).is_none()).collect();
    let scanned = scan_first(node, allow_plaintext, network, &mut store, &keys, &mut h, bucket);
    for u in wallet::inclusion::undone(&forgotten, &store, &payments) {
        println!("{}", wallet::words::record_undone(&u));
    }
    let stats = scanned.map_err(|e| {
        format!(
            "{e}\nThis wallet's record from block {} up was already forgotten; run `agc-wallet scan --node HOST:PORT` to complete the rescan. Your seed, award keys and outbox are untouched.",
            dropped.from
        )
    })?;
    scan_tail(&store, &stats, counts);
    Ok(())
}

/// ⭐ **Story 21.31: `checkpoint add FILE | show | clear --yes`**, the founder checkpoint this wallet holds (`wallet::founder`, where every sentence is).
fn checkpoint_cmd(io: &mut Io, path: &PathBuf, network: Network, rest: &[String]) -> Result<(), String> {
    use wallet::founder::{Checkpoint, FounderKeys, Held};
    let keys = FounderKeys::for_network(network);
    match rest.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["add", file] => {
            // Story 21.31: the read is bounded (`founder::MAX_FILE_BYTES`) before the file is read whole.
            let candidate = Checkpoint::read_file(std::path::Path::new(file))?;
            let store = unlock_for(io, path, network)?;
            for line in wallet::founder::add_lines(path, &keys, &candidate, &store) {
                println!("{line}");
            }
            Ok(())
        },
        ["show"] => {
            let store = unlock_for(io, path, network)?;
            for line in wallet::founder::show_lines(&Held::load(path, &keys), &keys, &store) {
                println!("{line}");
            }
            Ok(())
        },
        ["clear", "--yes"] => {
            let removed = Held::clear(path).map_err(|e| format!("the founder checkpoint record could not be removed: {e}"))?;
            println!("{}", if removed { "The founder checkpoint record was removed: this wallet holds none." } else { "This wallet held no founder checkpoint record; nothing was removed." });
            Ok(())
        },
        ["clear"] => Err("checkpoint clear removes the founder checkpoint this wallet holds; to do it, run `agc-wallet checkpoint clear --yes`".into()),
        _ => Err("usage: agc-wallet [--wallet FILE] checkpoint add FILE | checkpoint show | checkpoint clear --yes [--network main|test|local]   (FILE: a founder checkpoint, its 8,025 bytes or their hex)".into()),
    }
}

/// `check-blocks --node HOST:PORT [--from H] [--to H]` (`blocks.rs`): whole blocks, held to the hashes this wallet stored, tried with its keys. Changes nothing. Any
/// payment the wallet lacks, and any block that could not be checked, is a failed command.
fn check_blocks_cmd(io: &mut Io, path: &PathBuf, node: Option<&str>, from: Option<u64>, to: Option<u64>, allow_plaintext: bool, network: Network) -> Result<(), String> {
    let node = node.ok_or("check-blocks needs --node HOST:PORT")?;
    let transport = wallet::grpc::GrpcTransport::new_with(node, allow_plaintext).map_err(transport_text)?.with_network(network);
    let store = unlock_for(io, path, network)?;
    refuse_other_genesis(&store, path, Some(node))?;
    let mut h = Hasher::new().map_err(|e| e.to_string())?;
    let keys = keys_of(&store, &mut h)?;
    let key = wallet::enc::ScanKey::from_keys(&keys)
        .ok_or("this wallet's own key-exchange key is not a Grumpkin point, so it cannot check")?
        .with_award_pks(store.award_pks().map_err(|e| e.to_string())?);
    let r = wallet::blocks::check(&store, &key, &transport, network, from, to, &mut h).map_err(|e| e.to_string())?;
    if r.missing.is_empty() {
        println!("{}", wallet::words::check_blocks_fine(node, r.from, r.to, r.held_to, r.payments));
        println!("{}", wallet::words::CHECK_BLOCKS_LIMITS);
        return Ok(());
    }
    println!("{}", wallet::words::CHECK_BLOCKS_LIMITS);
    let missing: Vec<(u64, String)> = r.missing.iter().map(|m| (m.height, view::agc(u128::from(m.amount)))).collect();
    Err(wallet::words::check_blocks_missing(&missing, store.scanned_from()))
}

/// ⭐ Story 22.15: the last lines of `scan` and `rescan`: the imported openings still pending (only when there are some), the counts (only on request), and the
/// standing sentence that a scan does not promise to find every payment.
fn scan_tail(store: &Store, stats: &wallet::scan::ScanStats, counts: bool) {
    let pending = store.pending_imports();
    if pending > 0 {
        println!("{}", wallet::words::imports_pending(pending));
    }
    if counts {
        println!("{}", wallet::words::scan_counts(stats));
    }
    println!("{}", wallet::words::SCAN_NOT_PROMISED);
}

/// ⭐ **Story 22.15 (D-836, L9): `import-note`.** Records the opening of a payment the scan did not find (a wrong tag or a broken ciphertext); the SCAN stores the
/// note when it reads the block whose output has this commitment. Makes no network request. Each check refuses with its own sentence and changes nothing.
fn import_note(io: &mut Io, path: &PathBuf, network: Network, commitment: Option<&str>, amount: Option<&str>, rseed: Option<&str>, stamp: Option<&str>) -> Result<(), String> {
    let o = wallet::import::parse_opening(commitment, amount, rseed, stamp)?;
    let mut store = unlock_for(io, path, network)?;
    let mut h = Hasher::new().map_err(|e| e.to_string())?;
    let keys = keys_of(&store, &mut h)?;
    wallet::import::import_note(&mut store, &mut h, &keys, &o)?;
    let first_block = wallet::import::first_block_of(network, o.stamp);
    let past = store.last_scanned_height() >= first_block;
    println!("{}", wallet::words::import_recorded(o.stamp, past.then_some(first_block)));
    Ok(())
}

/// Scans the user's own node into the wallet and prints what was found, naming the node. Story 21.10: where the scan reached the tip, the payments it allows
/// the wallet to let go are let go and said, and each refused or unanswered payment still held is said with why. ⛔ For the wallet's own store only, never a
/// second node's copy of it.
fn scan_first(node: &str, allow_plaintext: bool, network: Network, store: &mut Store, keys: &Keys, h: &mut Hasher, bucket: u64) -> Result<wallet::scan::ScanStats, String> {
    // ⭐ Story 22.9: said once, before the scan, with what it costs.
    if bucket > 0 {
        println!("{}", wallet::grpc::scan_bucket_line(bucket));
    }
    match wallet::route::scan_node_founder(node, allow_plaintext, network, store, keys, h, bucket, true) {
        Ok(mut report) => {
            let outbox = wallet::route::outbox_dir(store.path());
            let not_released = match wallet::route::release_due(store, &outbox) {
                Ok(done) => {
                    (report.released, report.not_moved) = (done.released, done.not_moved);
                    None
                },
                Err(why) => Some(why),
            };
            for m in report.messages_at(Some(store.last_scanned_height())) {
                println!("{m}");
            }
            println!("{}", wallet::words::scanned_from(node, report.blocks_scanned as u64, store.last_scanned_height()));
            // The scan itself is done and saved whatever happens here: a failure to let a payment go is said, and every payment not moved stays held.
            match not_released.map_or_else(|| wallet::route::held(store, &outbox), Err) {
                Ok(held) => {
                    // One whose move just failed has been said, with the reason.
                    for (file, hold) in held.into_iter().filter(|(file, _)| !report.not_moved.iter().any(|n| n.file == *file)) {
                        println!("{}", wallet::words::held(&file, hold));
                    }
                },
                Err(why) => println!("{}", wallet::words::not_released(&why)),
            }
            Ok(report.stats)
        },
        Err(wallet::route::RouteError::Scan(failed)) => {
            for m in failed.partial.messages_at(Some(store.last_scanned_height())) {
                println!("{m}");
            }
            Err(format!("The scan of {} stopped: {failed}", wallet::words::your_node(node)))
        },
        Err(e) => Err(format!("The scan of {} could not run: {e}", wallet::words::your_node(node))),
    }
}

/// The unspent notes this store holds and their base units, for comparing two nodes' scans.
fn held_total(store: &Store, h: &mut Hasher, keys: &Keys) -> Result<(usize, u128), String> {
    let address_pk = keys.address().pk;
    let mut v: Vec<_> = store.unspent_notes(h, keys.spend_key()).map_err(|e| e.to_string())?.into_iter().filter(|n| n.pk == address_pk).collect();
    v.extend(unspent_award_notes(store, h)?);
    // Story 21.22: every note the node showed is compared, with or without a path.
    v.extend(store.unspent_without_path(h, &spend_keys(store, keys)?).map_err(|e| e.to_string())?);
    Ok((v.len(), v.iter().map(|n| u128::from(n.amount)).sum()))
}

/// The spend key and every bound award key's secret: a note is spent under one of them.
fn spend_keys(store: &Store, keys: &Keys) -> Result<Vec<Field>, String> {
    let entropy = store.entropy().map_err(|e| e.to_string())?;
    let mut sks = vec![*keys.spend_key()];
    for (c, _) in store.awards().map_err(|e| e.to_string())? {
        sks.push(*Keys::award_secret(&entropy, store.network().map_err(|e| e.to_string())?, &c).map_err(|e| e.to_string())?);
    }
    // ⭐ Story 22.12: and the one-time keys of the coinbase and Foundation notes it holds.
    let mut h = Hasher::new().map_err(|e| e.to_string())?;
    for (_, sk) in wallet::one_time::held(store, &mut h)? {
        sks.push(*sk);
    }
    Ok(sks)
}

/// `status --node HOST:PORT [--second-node HOST:PORT]`: says where each payment in the outbox is. A payment the wallet's own scan has decided (Story 21.9) is
/// MOVED to `archive/` (never deleted) with no node asked (Story 22.11); of the payments the scan cannot decide ONE a run, drawn at random, is asked of the
/// first node. ⭐ The second node's address is judged and its transport built, and it is NEVER called about a payment (Story 22.11; Stories 21.11 and 21.23 compare
/// headers). Every line names whose word it is (`wallet::words`).
fn status_cmd(io: &mut Io, path: &PathBuf, network: Network, node: Option<&str>, second: Option<&str>, allow_plaintext: bool) -> Result<(), String> {
    let node = node.ok_or("status needs --node HOST:PORT")?;
    let mut store = unlock_for(io, path, network)?;
    refuse_other_genesis(&store, path, Some(node))?;
    let first = wallet::grpc::GrpcTransport::new_with(node, allow_plaintext).map_err(transport_text)?.with_network(network);
    let other = second
        .map(|n| wallet::grpc::GrpcTransport::new_with(n, allow_plaintext).map(|t| t.with_network(network)).map_err(transport_text))
        .transpose()?;
    say_pair(node, &first, second, other.as_ref())?;
    // Story 21.18: the newest block first, so that a tip from beyond the future limit, or another network's chain, is refused before anything is done on
    // that node's word.
    let tip_line = wallet::chain::tip_age_line(&first, network)?;
    let a = wallet::status::Node { name: node, transport: &first };
    let b = other.as_ref().zip(second).map(|(t, n)| wallet::status::Node { name: n, transport: t });
    let report = wallet::status::check_outbox(path, &mut store, &a, b.as_ref())?;
    if report.lines.is_empty() {
        println!("The outbox holds no payment waiting for a block.");
        // Story 21.20: with no payment line to carry it, a node that is not the chain is said here.
        if let Some(line) = wallet::words::node_state(node, &first.node_sync()) {
            println!("{line}");
        }
    }
    for (file, lines) in &report.lines {
        println!("{}", file.display());
        for l in lines {
            println!("  {l}");
        }
    }
    // Story 21.10: `status` asks about outbox/ only. A refused payment holds its coin and stops `send`, so it is said here too.
    let outbox = wallet::route::outbox_dir(path);
    for (file, hold) in wallet::route::held(&store, &outbox)? {
        if wallet::route::is_set_aside(&file) {
            println!("{}", wallet::words::held(&file, hold));
        }
    }
    let (_, archived) = wallet::status::payments_beside(path, Some(&store.local_key().map_err(|e| e.to_string())?))?;
    println!("{} payment(s) archived beside this wallet, never deleted by it.", archived.len());
    println!("{tip_line}");
    // Story 22.11: said once, with or without a payment in the outbox.
    if let Some(line) = &report.second_node {
        println!("{line}");
    }
    // Story 21.23: the second node is compared at EVERY run with a second node, whatever the first node said of any payment (a negative verdict included): by block hash
    // and note root over whole header windows at the common tip. It is sent range requests only, never a payment, and never a block a payment chose.
    if let (Some(name), Some(t)) = (second, other.as_ref()) {
        for line in wallet::twonodes::comparison_lines((node, &first), (name, t), network) {
            println!("{line}");
        }
    }
    Ok(())
}

/// What the node's answer to an offer is called, in plain words, naming the node, with the file's place.
fn say_offered(o: wallet::route::Offered, path: &std::path::Path, node: &str) {
    use wallet::route::Offered;
    match o {
        Offered::Accepted => println!("{}", wallet::words::offered_accepted(node)),
        Offered::AlreadyPending => println!("{}", wallet::words::offered_pending(node)),
        Offered::PendingOther => println!("{}", wallet::words::offered_pending_other(node)),
        Offered::PendingUnattributed => println!("{}", wallet::words::offered_pending_unattributed(node)),
        Offered::AlreadyIncluded { height } => println!("{}", wallet::words::offered_included(node, height)),
        Offered::SpentByOther { height } => println!("{}", wallet::words::offered_included_other(node, height)),
        Offered::IncludedUnattributed { height } => println!("{}", wallet::words::offered_included_unattributed(node, height)),
    }
    println!("The payment is kept at {}.", path.display());
    if !o.settles() && wallet::route::is_unanswered(path) {
        println!("{}", wallet::words::offer_unsettled(path));
    }
}

/// `send`: the city is settled FIRST (DW-222, D-49): the override, else the default, else a refusal that spends nothing. Then (Story 3.7) the node is scanned,
/// the payment is built from the wallet's own note tree, written to the outbox, and offered; `wallet::route` is the library, this is the shell around it.
#[allow(clippy::too_many_arguments)]
fn send(
    io: &mut Io,
    path: &PathBuf,
    to: Option<String>,
    amount: Option<String>,
    city_override: Option<String>,
    epoch: Option<u32>,
    network: Network,
    node: Option<&str>,
    allow_plaintext: bool,
    despite_node_claim: bool,
    prefer_age_zero: bool,
    publish_my_city: bool,
    details_stdin: bool,
    bucket: u64,
    assume_yes: bool,
) -> Result<(), String> {
    // ⭐ Story 22.14: with `--details-stdin` the passphrase is read first and the details follow it on standard input; the arguments are not used.
    let mut early: Option<Store> = None;
    let (to, amount, city_override) = if details_stdin {
        let store = unlock_for(io, path, network)?;
        let d = io.details("send")?;
        early = Some(store);
        (d.to.as_ref().map(|v| v.to_string()), d.amount.as_ref().map(|v| v.to_string()), d.city.as_ref().map(|v| v.to_string()))
    } else {
        (to, amount, city_override)
    };
    let to = to.ok_or("send needs --to ADDRESS")?;
    let amount: u64 = amount.ok_or("send needs --amount N")?.parse().map_err(|_| "--amount needs a whole number of base units")?;
    if amount == 0 {
        return Err("--amount must be greater than zero".into());
    }
    let override_city = city_override.map(|c| c.parse::<u32>().map_err(|_| "--city needs an index".to_string())).transpose()?;
    let recipient = wallet::pair::PairAddress::from_text_for(&to, network).map_err(|e| e.to_string())?;
    let mut store = match early {
        Some(s) => s,
        None => unlock_for(io, path, network)?,
    };
    refuse_other_genesis(&store, path, node)?;
    let now = epoch.unwrap_or_else(|| view::epoch_of_height(network, store.last_scanned_height()));
    let plan = submit::plan_spend(store.default_city(), override_city, recipient.clone(), amount, now).map_err(|e| e.to_string())?;
    let roster = Roster::embedded().map_err(|e| e.to_string())?;
    println!("This payment publishes the city: {}", roster.get(plan.chosen.city).map_err(|e| e.to_string())?.describe());
    println!("{}", plan.warning);
    // ⭐ Story 22.8: what is published for a note that owes nothing, and what is not public at all.
    println!("{}", if publish_my_city { city::PUBLISHED_ANYWAY_NOTE } else { city::DRAWN_UNLESS_OWED_NOTE });
    println!("{}", city::PUBLIC_FIELDS_LINE);
    // Story 21.10: without a node there is no scan, so a held refused payment is judged from the scan the wallet already holds, and named.
    if node.is_none() {
        if let Some(stop) = wallet::route::refused_stop(&store, &wallet::route::outbox_dir(path))? {
            return Err(stop.to_string());
        }
    }
    let node = node.ok_or("Nothing was sent: send needs --node HOST:PORT, a node to scan for your notes' place in the note tree and to offer the payment to.")?;
    // Story 10.6 (D-211): a city the Foundation removed is refused by the chain, so by default the wallet builds no spend that names a city its node
    // says is removed; one announced for removal is a warning with the epochs of notice.
    // ⭐ Story 22.8: the node is asked ONCE; its answer judges the chosen city and gives the cities never drawn for a tuple that owes nothing.
    let term = fetch_term(node, allow_plaintext);
    check_spend_city(node, plan.chosen.city, &term, despite_node_claim, wallet::term::Building::Payment)?;
    let settings = wallet::send::SpendSettings { prefer_age_zero, publish_own_city: publish_my_city, removed: removed_by(&term) };
    let mut h = Hasher::new().map_err(|e| e.to_string())?;
    let keys = keys_of(&store, &mut h)?;
    let transport = wallet::grpc::GrpcTransport::new_with(node, allow_plaintext)
        .map_err(|e| format!("Nothing was sent: {}", transport_text(e)))?
        .with_network(network)
        .with_scan_bucket(bucket);
    if bucket > 0 {
        println!("{}", wallet::grpc::scan_bucket_line(bucket));
    }
    let outbox = wallet::route::outbox_dir(path);
    let shown = wallet::words::recipient_shown(&recipient.to_text(network));
    let confirm = Confirm { io: std::cell::RefCell::new(io), roster: &roster, to: shown, assume_yes };
    let one = Confirmed { confirm: &confirm, prover: wallet::route::DefaultProver(wallet::plonk::prover::Circuit::One) };
    let two = Confirmed { confirm: &confirm, prover: wallet::route::DefaultProver(wallet::plonk::prover::Circuit::Two) };
    // The payment's epoch is the epoch of the block it will land in (the one after the tip the scan reaches); `--epoch` overrides it.
    let req = wallet::route::SendRequest { recipient, amount, city: plan.chosen.city, network, epoch, settings };
    let sent = wallet::route::send_through_node(&mut store, &mut h, &keys, node, &transport, &req, &outbox, &one, &two);
    let sent = sent.map_err(|e| e.to_string())?;
    for m in sent.scan.messages_at(Some(store.last_scanned_height())) {
        println!("{m}");
    }
    if !sent.offered.settles() {
        println!("{}", wallet::words::NOT_SUBMITTED_LEAD);
    }
    if let Some(p) = &sent.preview {
        println!("{}", p.render());
    } else if sent.two_input {
        println!("{}", wallet::words::two_notes_together(sent.wire_len));
    }
    for w in &sent.warnings {
        println!("{w}");
    }
    let (fee, owed) = (view::agc(u128::from(sent.fee)), view::agc(u128::from(sent.owed)));
    println!("{}", city::published_line(&sent.published));
    if sent.offered.settles() {
        println!("{}", wallet::words::fee_and_owed(node, &fee, &owed, sent.wire_len));
    } else {
        println!("{}", wallet::words::built_not_submitted(&fee, &owed, sent.wire_len));
    }
    say_offered(sent.offered, &sent.path, node);
    Ok(())
}

/// `submit FILE --node HOST:PORT`: offers a payment kept in the outbox again (after an unreachable node, or a timeout). The node is asked where the payment is
/// FIRST, so a coin it says is pending or spent is never offered again, whoever's payment it names (Story 21.3). The file is never touched. Story 21.10: a
/// refusal is that node's word, so it settles nothing: an unanswered-offer guard on the file stays.
fn submit_cmd(io: &mut Io, path: &PathBuf, file: &str, node: Option<&str>, allow_plaintext: bool) -> Result<(), String> {
    let node = node.ok_or("submit needs --node HOST:PORT")?;
    let transport = wallet::grpc::GrpcTransport::new_with(node, allow_plaintext).map_err(|e| format!("Nothing was offered: {}", transport_text(e)))?;
    let file = std::path::Path::new(file);
    // ⭐ Story 22.14: a payment file is sealed under the wallet's key, so `submit` asks for the passphrase. It unlocks the wallet only to derive the file key (`store.local_key()`) and takes no network, as before.
    let store = unlock(io, path)?;
    let local = store.local_key().map_err(|e| e.to_string())?;
    match wallet::route::offer_file(file, &transport, Some(&local)) {
        Ok(o) => {
            wallet::route::settle_marker(file, o);
            say_offered(o, file, node);
            match wallet::route::place_of(file, &wallet::route::outbox_dir(path)) {
                wallet::route::Place::Refused => println!("{}", wallet::words::STILL_IN_REFUSED),
                wallet::route::Place::Abandoned => println!("{}", wallet::words::STILL_LET_GO),
                _ => {},
            }
            Ok(())
        },
        Err(submit::SubmitError::Rejected(reason)) => {
            let place = wallet::route::place_of(file, &wallet::route::outbox_dir(path));
            Err(wallet::words::refused_on_submit(node, &reason, file, place))
        },
        // Any other failure of the node call may come after bytes were sent (the first question carries the whole payment), as `send` takes it.
        Err(submit::SubmitError::Unreachable(why)) => {
            let place = wallet::route::place_of(file, &wallet::route::outbox_dir(path));
            Err(wallet::words::no_answer_on_submit(&why, file, place))
        },
        // What is left stopped before a node was asked: the file could not be read, or is not a payment.
        Err(e) => Err(format!("The payment was not offered: {e}")),
    }
}

/// **Story 18.5: `abandon FILE`.** Lets go of a payment kept in the outbox, or in `outbox/refused/` (Story 21.10), so its note can be spent again, on the
/// user's own word: it asks no node, so it warns first (`words::abandon_warning`: with no record of the payment, that a new payment from another coin may pay
/// twice and the balance may count a coin already spent; where the wallet's own checked scan records it as mined, or its coin as spent by another payment,
/// that instead) and goes on only if the user types `abandon`. The file is MOVED to
/// `outbox/abandoned/`, never deleted, where the scan still watches for it.
fn abandon_cmd(io: &mut Io, path: &PathBuf, rest: &[String]) -> Result<(), String> {
    let file = std::path::Path::new(&rest[0]);
    // The path is judged BEFORE the warning, so the user is never asked to confirm something that cannot happen: it must be a payment in THIS wallet's outbox.
    let outbox = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(std::path::Path::new(".")).join("outbox");
    wallet::route::check_abandonable(file, &outbox)?;
    // The store is opened (and locked) first: the passphrase proves the user owns this wallet, and no other command runs on it meanwhile.
    let store = unlock(io, path)?;
    // Story 21.10: what the wallet's own scan records of the payment decides what is true to warn of.
    let record = wallet::route::record_of_file(&store, file)?;
    println!("{}", wallet::words::abandon_warning(file, record.as_ref()));
    let answer = io.ask("Type `abandon` to let this payment go, anything else to keep it: ")?;
    if answer.trim() != "abandon" {
        return Err("Nothing was changed: the payment is where it was and still holds its note.".into());
    }
    let moved = wallet::route::abandon(file, &outbox)?;
    println!("{}", wallet::words::let_go(&moved, record.as_ref()));
    Ok(())
}

/// Why [`check_term`] did not hand back a notice. A typed split, so rewording a message can never turn the wallet's refusal into "could not check".
#[derive(Debug, PartialEq, Eq)]
enum TermCheck {
    /// The wallet's own refusal, on the node's claim that the Foundation removed the city: no spend naming it is built unless the user sets the claim
    /// aside (`--despite-node-claim`). Nothing was spent.
    Refused(city::CityError),
    /// The node could not be asked, or its answer was refused as malformed.
    Unavailable(String),
}

/// Story 10.6: asks `node` for its term answer and judges what it says of `city`. ⛔ Story 21.5 (L13): the question names NO city; the wallet finds
/// its own in the whole answer, so the request tells the node nothing about which city the user holds.
fn check_term(node: &str, city: u32, allow_plaintext: bool) -> Result<wallet::term::CityNotice, TermCheck> {
    judge_term(city, &fetch_term(node, allow_plaintext))
}

/// Asks `node` for its term answer, once. `Err` carries the words of why it could not be had (the node could not be reached or its answer was refused as malformed).
fn fetch_term(node: &str, allow_plaintext: bool) -> Result<wallet::term::TermView, String> {
    use wallet::submit::TransportError as T;
    let text = |e: T| match e {
        T::Rejected(s) | T::Unreachable(s) | T::Malformed(s) | T::Protocol(s) => s,
    };
    let transport = wallet::grpc::GrpcTransport::new_with(node, allow_plaintext).map_err(text)?;
    transport.term(None).map_err(text)
}

/// What the answer `term` says of `city`.
fn judge_term(city: u32, term: &Result<wallet::term::TermView, String>) -> Result<wallet::term::CityNotice, TermCheck> {
    match term {
        Ok(view) => wallet::term::check_city(city, view).map_err(TermCheck::Refused),
        Err(why) => Err(TermCheck::Unavailable(why.clone())),
    }
}

/// ⭐ Story 22.8: the cities the node's one term answer lists as removed, never drawn for a tuple that owes nothing. A node that could not be asked lists none (the draw is
/// from the whole roster, and a refusal then costs the user a retry, never money).
fn removed_by(term: &Result<wallet::term::TermView, String>) -> Vec<u32> {
    term.as_ref().map(wallet::term::removed_cities).unwrap_or_default()
}

/// The one-time-key notes not yet spent (award notes, and since Story 22.12 coinbase and Foundation notes): such a note is spent with its own key, so its nullifier is under that key, and "spent" is judged against it.
fn unspent_award_notes(store: &Store, h: &mut Hasher) -> Result<Vec<wallet::note::Note>, String> {
    let mut out = Vec::new();
    for (c, pk) in store.awards().map_err(|e| e.to_string())? {
        let network = store.network().map_err(|e| e.to_string())?;
        let sk = Keys::award_secret(&store.entropy().map_err(|e| e.to_string())?, network, &c).map_err(|e| e.to_string())?;
        for n in store.notes().map_err(|e| e.to_string())?.into_iter().filter(|n| n.pk == pk) {
            let nf = n.nullifier(h, &sk).map_err(|e| e.to_string())?;
            if !store.spent_nullifiers().contains(&hex(&nf)) {
                out.push(n);
            }
        }
    }
    // ⭐ Story 22.12: and the notes paid to a one-time key (a block this wallet mined, a Foundation payment), swept the same way.
    out.extend(wallet::one_time::unspent(store, h)?);
    Ok(out)
}

fn parse_c(s: &str) -> Result<Field, String> {
    let bad = || "--c is the award's code: exactly 64 hex characters".to_string();
    let t = s.trim();
    let s = t.strip_prefix("0x").unwrap_or(t);
    if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad());
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).map_err(|_| bad())?;
    }
    Ok(out)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// ⭐ Story 22.12 (D-836, T6): prints the next unused Foundation payee key and its index, and records `foundation_next + 1` in one atomic save. The key is for ONE payment: the
/// director pays it once, so an address never lists what this wallet received from the Foundation. The seed never leaves the wallet.
fn foundation_pk(io: &mut Io, path: &PathBuf, network: Network) -> Result<(), String> {
    let mut store = unlock_for(io, path, network)?;
    let entropy = store.entropy().map_err(|e| e.to_string())?;
    let mut h = Hasher::new().map_err(|e| e.to_string())?;
    let mut index = store.foundation_next();
    if index >= wallet::enc::FOUNDATION_MAX_INDEX {
        return Err(format!("{index} Foundation keys have been handed out, the most this wallet derives a window for ({}); nothing was recorded", wallet::enc::FOUNDATION_MAX_INDEX));
    }
    // Derived before anything is recorded. An index whose secret is zero (2^-248) names no key: it is stepped past, never failed on for ever.
    let pk = loop {
        match Keys::foundation_pk(&entropy, network, index, &mut h) {
            Ok(pk) => break pk,
            Err(wallet::keys::KeyError::DegenerateKey) => {
                index += 1;
                store.raise_foundation_next(index).map_err(|e| e.to_string())?;
            },
            Err(e) => return Err(e.to_string()),
        }
    };
    let never_scanned = store.last_scanned_height() == 0;
    let handed = store.hand_out_foundation_index().map_err(|e| e.to_string())?;
    debug_assert_eq!(handed, index);
    println!("{}\nindex {handed}", hex(&pk));
    println!("Give this key to the Foundation's director for ONE payment; it is not your address. A payment to it is found by `scan`, kept apart from your ordinary coins, and moved to your address by `sweep`. What this buys is that your address no longer lists what you received; the amount of a Foundation payment is public.");
    // A wallet restored from its phrase has no counter until a scan raises it past the payments already made, so a key handed out before the scan may be one already paid.
    if never_scanned {
        println!("This wallet has not scanned a block yet. If it was restored from its phrase, run `scan` before handing out a key: until a scan finds the Foundation payments already made, the counter starts at 0 and this key may be one the director has already paid.");
    }
    Ok(())
}

/// ⭐ Story 22.12 (D-836, T7): prints `HEIGHT PK_HEX TAG_HEX` for heights `from` to `from + count - 1` (1 to 8,192 of them), the file `agc_miner --coinbase-keys` reads. The tag is
/// 64 zero digits: a coinbase note is found by its key, not by a tag. Nothing is saved. A miner who runs for longer than one file needs asks again from the next height.
fn coinbase_keys(io: &mut Io, path: &PathBuf, network: Network, from: Option<u64>, count: Option<u64>) -> Result<(), String> {
    const MAX: u64 = 8_192;
    let from = from.ok_or("coinbase-keys needs --from H (the first block height)")?;
    let count = count.ok_or("coinbase-keys needs --count N (1 to 8192 blocks)")?;
    if !(1..=MAX).contains(&count) {
        return Err(format!("--count must be from 1 to {MAX}; ask again from the next height for more"));
    }
    let last = from.checked_add(count - 1).ok_or("--from and --count run past the largest block height")?;
    let store = unlock_for(io, path, network)?;
    let entropy = store.entropy().map_err(|e| e.to_string())?;
    let mut h = Hasher::new().map_err(|e| e.to_string())?;
    let root = Keys::coinbase_root(&entropy, network).map_err(|e| e.to_string())?;
    let tag = "00".repeat(32);
    let mut out = String::new();
    for height in from..=last {
        let sk = Keys::coinbase_secret_of(&root, network, height).map_err(|e| e.to_string())?;
        let pk = h.pk(&sk).map_err(|e| e.to_string())?;
        out.push_str(&format!("{height} {} {tag}\n", hex(&pk)));
    }
    print!("{out}");
    Ok(())
}

/// Story 9.13 (D-141 2.5, W-1/W-3): derives the one-time key for the award whose code is `C`, records it, and prints the `pk` to give the city
/// (`agc_pay sync --payee-pk`). The same `C` again prints the same `pk` and changes nothing. The seed never leaves the wallet.
fn award_pk(io: &mut Io, path: &PathBuf, c: Option<String>, network: Network, details_stdin: bool) -> Result<(), String> {
    // ⭐ Story 22.14: with `--details-stdin` the passphrase is read first and the line `c HEX` follows it.
    let (mut store, c) = if details_stdin {
        let store = unlock_for(io, path, network)?;
        let d = io.details("award-pk")?;
        let c = parse_c(d.c.as_ref().map(|v| v.as_str()).ok_or("award-pk needs the line `c HEX` (the award's code)")?)?;
        (store, c)
    } else {
        let c = parse_c(&c.ok_or("award-pk needs --c HEX (the award's code)")?)?;
        (unlock_for(io, path, network)?, c)
    };
    let entropy = store.entropy().map_err(|e| e.to_string())?;
    let mut h = Hasher::new().map_err(|e| e.to_string())?;
    let pk = Keys::award_pk(&entropy, network, &c, &mut h).map_err(|e| e.to_string())?;
    let new = store.record_award(&c, &pk).map_err(|e| e.to_string())?;
    println!("{}", hex(&pk));
    if new {
        println!("Recorded. Give this key to the city for this award, once; it is never your address and never used for another award.");
        if store.last_scanned_height() > 0 {
            println!("This wallet has already scanned {} block(s). A release already paid to this key sits in blocks scanned before it was known, so scan again from the start to find it.", store.last_scanned_height());
        }
    } else {
        println!("Already recorded for this award; nothing changed.");
    }
    Ok(())
}

/// Story 9.13 (D-141 2.4, W-2): picks one award note, a random city, and says what age and `owed` the sweep will publish. Story 3.7: with `--node` it scans,
/// builds the sweep from the wallet's own path, writes it to the outbox and offers it, as `send` does, and prints the plan it ACTUALLY built (from the post-scan
/// state); without a node it prints a provisional plan from what the wallet already holds, and stops. Story 21.5 (DW-953): the city it draws gets the
/// same term check as `send`'s, before anything is proved.
#[allow(clippy::too_many_arguments)]
fn sweep(io: &mut Io, path: &PathBuf, epoch: Option<u32>, network: Network, node: Option<&str>, allow_plaintext: bool, despite_node_claim: bool, bucket: u64, assume_yes: bool) -> Result<(), String> {
    let mut store = unlock_for(io, path, network)?;
    refuse_other_genesis(&store, path, node)?;
    let mut h = Hasher::new().map_err(|e| e.to_string())?;
    let roster = Roster::embedded().map_err(|e| e.to_string())?;
    let Some(node) = node else {
        let now = epoch.unwrap_or_else(|| view::epoch_of_height(network, store.last_scanned_height()));
        let award_notes = unspent_award_notes(&store, &mut h)?;
        let pks: Vec<Field> = award_notes.iter().map(|n| n.pk).collect();
        let plan = wallet::send::plan_sweep(&award_notes, &pks, now).map_err(|e| e.to_string())?;
        println!("(Provisional: from the notes this wallet already holds, without a scan. The city is drawn again when the sweep is built.)");
        println!("{}", plan.message);
        println!("City published: {}", roster.get(plan.city).map_err(|e| e.to_string())?.describe());
        println!("To your own address: {} (after owed {} and fee {}).", view::agc(u128::from(plan.receives)), plan.owed, plan.fee);
        return Err("Nothing was swept: sweep needs --node HOST:PORT, a node to scan for the note's place in the note tree and to offer the sweep to.".into());
    };
    let keys = keys_of(&store, &mut h)?;
    let transport = wallet::grpc::GrpcTransport::new_with(node, allow_plaintext)
        .map_err(|e| format!("Nothing was swept: {}", transport_text(e)))?
        .with_network(network)
        .with_scan_bucket(bucket);
    if bucket > 0 {
        println!("{}", wallet::grpc::scan_bucket_line(bucket));
    }
    let outbox = wallet::route::outbox_dir(path);
    let shown = wallet::words::own_address_shown(&keys.pair_address().to_text(network));
    let confirm = Confirm { io: std::cell::RefCell::new(io), roster: &roster, to: shown, assume_yes };
    let prover = Confirmed { confirm: &confirm, prover: wallet::route::DefaultProver(wallet::plonk::prover::Circuit::One) };
    // ⭐ Story 22.8: the node is asked ONCE, before the scan; its answer gives the cities the draw never takes, and judges the city drawn.
    let term = fetch_term(node, allow_plaintext);
    let removed = removed_by(&term);
    let mut city_check = |city: u32| check_spend_city(node, city, &term, despite_node_claim, wallet::term::Building::Sweep);
    let swept = match wallet::route::sweep_through_node_checked_removing(&mut store, &mut h, &keys, node, &transport, network, epoch, &outbox, &prover, &removed, &mut city_check) {
        Ok(swept) => swept,
        Err(stop) => {
            // Story 21.5: the scan has already changed the wallet file, so what it found is said even where the city check stopped the sweep.
            if let wallet::route::SendStop::City { scan, .. } = &stop {
                for m in scan.messages_at(Some(store.last_scanned_height())) {
                    println!("{m}");
                }
            }
            return Err(stop.to_string());
        },
    };
    for m in swept.scan.messages_at(Some(store.last_scanned_height())) {
        println!("{m}");
    }
    if !swept.offered.settles() {
        println!("{}", wallet::words::NOT_SUBMITTED_LEAD);
    }
    println!("{}", swept.plan.message);
    println!("City published: {}", roster.get(swept.plan.city).map_err(|e| e.to_string())?.describe());
    println!("To your own address: {} (after owed {} and fee {}).", view::agc(u128::from(swept.plan.receives)), swept.plan.owed, swept.plan.fee);
    say_offered(swept.offered, &swept.path, node);
    Ok(())
}
