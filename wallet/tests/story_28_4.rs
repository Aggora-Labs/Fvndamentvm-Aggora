//! Story 28.4: the test-coin tap. The REAL `agc-tap` binary, building REAL payments with the pinned prover, against a stub node on a loopback port.
//! Every call is a new process, so what a second call refuses it refuses from what is on disk. Run: `cargo test --release --test story_28_4` (from `wallet/`).
mod common;
#[path = "common/stub.rs"]
mod stub;

use agc_constants::Network;
use prost::Message;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use stub::*;
use wallet::hash::{from_u64, Field, Hasher};
use wallet::keys::Keys;
use wallet::note::Note;
use wallet::store::{Kdf, Store};

const NET: Network = Network::LocalNet;
const COIN: u64 = 1_000_000_000;
const HEIGHT: u64 = 12;

struct Tap {
    path: PathBuf,
    entropy: Vec<u8>,
}

fn tap_on(network: Network, name: &str) -> Tap {
    let mut h = Hasher::new().unwrap();
    let (entropy, keys) = Keys::generate(network, &mut h).unwrap();
    let dir = std::env::temp_dir().join(format!("agc-story-28-4-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tap.agcw");
    let mut store = Store::create(&path, "pw", Kdf::TESTING, &entropy, network, keys.address(), true).unwrap();
    store.set_default_city(6).unwrap();
    Tap { path, entropy: entropy.to_vec() }
}

fn command(tap: &Tap, args: &[&str]) -> Child {
    let mut child = Command::new(env!("CARGO_BIN_EXE_agc-tap"))
        .args(["--wallet", tap.path.to_str().unwrap(), "--passphrase-stdin"])
        .args(args)
        .env("AGC_PLONK_DIR", common::assets())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(b"pw\n");
    child
}

/// (exit status, stdout, stderr)
fn said(o: Output) -> (i32, String, String) {
    (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into(), String::from_utf8_lossy(&o.stderr).into())
}

fn run(tap: &Tap, args: &[&str]) -> (i32, String, String) {
    said(command(tap, args).wait_with_output().unwrap())
}

fn pay_args<'a>(node: &'a str, extra: &[&'a str], to: &'a str) -> Vec<&'a str> {
    let mut args = vec!["--network", "local", "--node", node];
    args.extend_from_slice(extra);
    args.extend_from_slice(&["pay", to]);
    args
}

fn pay(tap: &Tap, node: &str, extra: &[&str], to: &str) -> (i32, String, String) {
    run(tap, &pay_args(node, extra, to))
}

fn address_on(network: Network) -> String {
    let mut h = Hasher::new().unwrap();
    let (_, keys) = Keys::generate(network, &mut h).unwrap();
    keys.pair_address().to_text(network)
}

/// The key `miner-key` prints: what `agc_miner --coinbase-pk` is given.
fn miner_key(tap: &Tap) -> Field {
    let (code, out, err) = run(tap, &["--network", "local", "miner-key"]);
    assert_eq!(code, 0, "{out} {err}");
    let text = out.trim();
    assert_eq!(text.len(), 64, "{text}");
    std::array::from_fn(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap())
}

fn record(tap: &Tap) -> Vec<serde_json::Value> {
    let mut name = tap.path.clone().into_os_string();
    name.push(".tap");
    match std::fs::read(PathBuf::from(name)) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap(),
        Err(_) => Vec::new(),
    }
}

fn payments(tap: &Tap) -> usize {
    std::fs::read_dir(tap.path.parent().unwrap().join("outbox"))
        .map(|d| d.filter(|e| e.as_ref().unwrap().path().extension().is_some_and(|x| x == "agcpay")).count())
        .unwrap_or(0)
}

// ---- the node ------------------------------------------------------------------------------------------------------------------------

struct Node {
    addr: String,
    log: Arc<Mutex<Vec<String>>>,
    /// While set, the node does not answer the scan.
    hold: Arc<AtomicBool>,
}

impl Node {
    fn asked(&self, method: &str) -> usize {
        self.log.lock().unwrap().iter().filter(|n| *n == method).count()
    }
}

/// `HEIGHT` blocks, each one coinbase to `pk` as the node derives it (`r` = the height). `takes`: whether the node accepts a payment or is down for it.
fn node(pk: Field, takes: bool) -> Node {
    let mut h = Hasher::new().unwrap();
    let notes: Vec<Note> = (1..=HEIGHT)
        .map(|k| Note { leaf_index: Some(k), ..Note::new(&mut h, pk, 4_398 * COIN, from_u64(k), wallet::view::epoch_of_height(NET, k)).unwrap() })
        .collect();
    let hashes: Vec<Field> = (1..=HEIGHT).map(|k| h.sponge(&[from_u64(0xB10C), from_u64(k)]).unwrap()).collect();
    let leaves: Vec<Field> = std::iter::once(agc_constants::agc_network_leaf(NET)).chain(notes.iter().map(|n| n.commitment)).collect();
    let root = hand_root(&mut h, &leaves);
    let log: Arc<Mutex<Vec<String>>> = Default::default();
    let hold: Arc<AtomicBool> = Default::default();
    let (seen, held) = (log.clone(), hold.clone());
    let handler: Handler = Arc::new(move |name: &str, bytes: &[u8]| {
        seen.lock().unwrap().push(name.to_string());
        let hash_at = |k: u64| if k == 0 { wallet::chain::genesis_id(NET).to_vec() } else { hashes[k as usize - 1].to_vec() };
        match name {
            "GetAgcPublicNotes" => {
                while held.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(20));
                }
                let r = PubReq::decode(bytes).unwrap();
                let blocks = (r.start..r.end.min(HEIGHT + 1))
                    .map(|k| {
                        let n = &notes[k as usize - 1];
                        let note = PubNote { leaf_index: k, pk: n.pk.to_vec(), amount: n.amount, r: n.r.to_vec(), stamp: n.stamp, commitment: n.commitment.to_vec(), tag_field: vec![0; 32] };
                        PubBlock { height: k, hash: hash_at(k), prev_hash: hash_at(k - 1), epoch: wallet::view::epoch_of_height(NET, k), first_index: k, output_count: 1, notes: vec![note] }
                    })
                    .collect();
                Ok(PubResp { tip_height: HEIGHT, tip_hash: hash_at(HEIGHT), max_range: 128, blocks, tip_note_root: root.to_vec() }.encode_to_vec())
            },
            "GetAgcEncryptedOutputs" => {
                let r = PubReq::decode(bytes).unwrap();
                let blocks: Vec<EncBlock> = (r.start..r.end.min(HEIGHT + 1)).map(|k| EncBlock { height: k, hash: hash_at(k), first_index: k, output_count: 1, ..Default::default() }).collect();
                let next = r.start + blocks.len() as u64;
                Ok(EncResp { tip_height: HEIGHT, tip_hash: hash_at(HEIGHT), max_range: 32, max_outputs: 1 << 20, blocks, next_height: next }.encode_to_vec())
            },
            "GetAgcPaymentStatus" => Ok(StatusResp { tip_height: HEIGHT, safe_depth: 1_440, ..Default::default() }.encode_to_vec()),
            "SubmitAgcPayment" if takes => Ok(Vec::new()),
            "SubmitAgcPayment" => Err(tonic::Status::unavailable("the node is shutting down")),
            other => Err(tonic::Status::unimplemented(format!("{other} is not served by this stub"))),
        }
    });
    Node { addr: serve(handler), log, hold }
}

fn dead_node() -> String {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string()
}

// ---- the tests -----------------------------------------------------------------------------------------------------------------------

/// The tap's only coins are coinbases to the key `miner-key` prints; one request is sent, the node is offered one payment, and the record names it.
#[test]
fn story_28_4_a_tap_holding_only_mined_coins_pays_a_first_request() {
    let tap = tap_on(NET, "first");
    let node = node(miner_key(&tap), true);
    let (code, out, err) = pay(&tap, &node.addr, &[], &address_on(NET));
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("Sent 10.000000000 AGC of test coins."), "{out}");
    assert_eq!(node.asked("SubmitAgcPayment"), 1);
    assert_eq!(payments(&tap), 1);
    let record = record(&tap);
    assert_eq!(record.len(), 1);
    assert_eq!((record[0]["amount"].as_u64(), record[0]["state"].as_str()), (Some(10 * COIN), Some("sent")));
}

#[test]
fn story_28_4_a_second_request_inside_the_limit_is_refused_after_a_restart_too() {
    let tap = tap_on(NET, "limit");
    let node = node(miner_key(&tap), true);
    let to = address_on(NET);
    let (code, out, err) = pay(&tap, &node.addr, &[], &to);
    assert_eq!(code, 0, "{out} {err}");
    let asked = node.log.lock().unwrap().len();
    let (code, out, err) = pay(&tap, &node.addr, &[], &to);
    assert_eq!(code, 2, "{out} {err}");
    assert!(err.contains("already served in the last 24 hour(s). Nothing was sent."), "{err}");
    assert_eq!(node.log.lock().unwrap().len(), asked, "a refused request asks the node nothing");
    assert_eq!((payments(&tap), record(&tap).len()), (1, 1));
    // What an asker types after the address is not a setting.
    let mut args = pay_args(&node.addr, &[], &to);
    args.extend_from_slice(&["--every-hours", "1"]);
    let (code, _, err) = run(&tap, &args);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("nothing may follow the address"), "{err}");
    // A day later (the entry moved back in time) the same address is served again.
    let mut entries = record(&tap);
    entries[0]["at"] = (entries[0]["at"].as_u64().unwrap() - 25 * 3_600).into();
    let mut name = tap.path.clone().into_os_string();
    name.push(".tap");
    std::fs::write(PathBuf::from(name), serde_json::to_vec(&entries).unwrap()).unwrap();
    let (code, out, err) = pay(&tap, &node.addr, &[], &to);
    assert_eq!(code, 0, "{out} {err}");
    assert_eq!(record(&tap).len(), 2);
}

/// The first request is held inside its scan; a second, for the same address, is made while it is: it is turned away, and one payment exists.
#[test]
fn story_28_4_two_requests_at_the_same_moment_do_not_both_pay() {
    let tap = tap_on(NET, "moment");
    let node = node(miner_key(&tap), true);
    let to = address_on(NET);
    node.hold.store(true, Ordering::SeqCst);
    let first = command(&tap, &pay_args(&node.addr, &[], &to));
    let start = Instant::now();
    while node.asked("GetAgcPublicNotes") == 0 {
        assert!(start.elapsed() < Duration::from_secs(60), "the first request never reached its scan");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(record(&tap)[0]["state"].as_str(), Some("started"), "written before anything is built");
    let (code, out, err) = pay(&tap, &node.addr, &[], &to);
    node.hold.store(false, Ordering::SeqCst);
    let (first_code, first_out, first_err) = said(first.wait_with_output().unwrap());
    assert_eq!(code, 1, "{out} {err}");
    assert!(err.contains("is in use"), "{err}");
    assert_eq!(first_code, 0, "{first_out} {first_err}");
    assert_eq!((node.asked("SubmitAgcPayment"), payments(&tap), record(&tap).len()), (1, 1, 1));
}

#[test]
fn story_28_4_the_tap_serves_no_more_than_its_daily_number() {
    let tap = tap_on(NET, "daily");
    let node = node(miner_key(&tap), true);
    let (code, out, err) = pay(&tap, &node.addr, &["--per-day", "1", "--amount", "3"], &address_on(NET));
    assert_eq!(code, 0, "{out} {err}");
    let (code, out, err) = pay(&tap, &node.addr, &["--per-day", "1"], &address_on(NET));
    assert_eq!(code, 2, "{out} {err}");
    assert!(err.contains("its limit"), "{err}");
    assert_eq!((node.asked("SubmitAgcPayment"), record(&tap).len()), (1, 1));
}

/// No payment built: not counted. A payment built that the node did not take: counted, because it may still arrive.
#[test]
fn story_28_4_only_a_request_that_built_a_payment_is_counted() {
    let tap = tap_on(NET, "counted");
    let pk = miner_key(&tap);
    let to = address_on(NET);
    let (code, out, err) = pay(&tap, &dead_node(), &[], &to);
    assert_eq!(code, 1, "{out} {err}");
    assert!(err.contains("Nothing was sent"), "{err}");
    assert!(record(&tap).is_empty());
    // More than the tap holds in any one note or two: nothing is built either.
    let down = node(pk, false);
    let (code, out, err) = pay(&tap, &down.addr, &["--amount", "1000000"], &to);
    assert_eq!(code, 1, "{out} {err}");
    assert!(record(&tap).is_empty());
    let (code, out, err) = pay(&tap, &down.addr, &[], &to);
    assert_eq!(code, 3, "{out} {err}");
    assert!(err.contains("may already be in the network"), "{err}");
    assert_eq!(record(&tap)[0]["state"].as_str(), Some("unsettled"));
    let (code, _, err) = pay(&tap, &down.addr, &[], &to);
    assert_eq!(code, 2, "{err}");
    // While that payment is unsettled the wallet builds no other, and the other asker's limit is not used up.
    let (code, _, err) = pay(&tap, &down.addr, &[], &address_on(NET));
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("Nothing new was built"), "{err}");
    assert_eq!((payments(&tap), record(&tap).len()), (1, 1));
}

#[test]
fn story_28_4_the_tap_never_runs_on_mainnet() {
    let tap = tap_on(NET, "main-flag");
    let node = node(miner_key(&tap), true);
    let to = address_on(NET);
    let (code, _, err) = run(&tap, &["--network", "main", "--node", &node.addr, "pay", &to]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("never runs on MainNet"), "{err}");
    // A MainNet wallet file, whatever the flag says (`test` is the default).
    let main = tap_on(Network::MainNet, "main-file");
    for args in [vec!["--node", node.addr.as_str(), "pay", to.as_str()], vec!["miner-key"]] {
        let (code, out, err) = run(&main, &args);
        assert_eq!(code, 1, "{out} {err}");
        assert!(out.is_empty() && err.contains("never runs on MainNet"), "{out} {err}");
    }
    // A TestNet tap is given a MainNet address.
    let test = tap_on(Network::TestNet, "main-address");
    let (code, _, err) = run(&test, &["--node", &node.addr, "pay", &address_on(Network::MainNet)]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("MainNet"), "{err}");
    assert!(node.log.lock().unwrap().is_empty(), "nothing was asked of a node: {:?}", node.log.lock().unwrap());
    assert!(record(&tap).is_empty() && record(&main).is_empty() && record(&test).is_empty());
}

/// A Foundation payment to the tap's wallet is under a one-time key, and the tap does not spend it: with nothing mined it sends nothing.
#[test]
fn story_28_4_the_tap_never_spends_a_foundation_payment() {
    let tap = tap_on(NET, "foundation");
    let mut h = Hasher::new().unwrap();
    let foundation = Keys::foundation_pk(&tap.entropy, NET, 0, &mut h).unwrap();
    let node = node(foundation, true);
    let (code, out, err) = pay(&tap, &node.addr, &[], &address_on(NET));
    assert_eq!(code, 1, "{out} {err}");
    assert_eq!((node.asked("SubmitAgcPayment"), payments(&tap), record(&tap).len()), (0, 0, 0));
    // The wallet did find them: it is the tap that will not spend them.
    assert!(!Store::open(&tap.path, "pw").unwrap().notes().unwrap().is_empty());
}
