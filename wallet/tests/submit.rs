//! Story 3.3b (wallet half, D-99): submit/confirm against an in-memory stub of `Transport`, and the DW-222 city hand-off.
//! Needs no `bb`: the payment file is synthetic bytes laid out `root | nullifier | ...`, exactly `send::wire_size()` long.
//! The layout is pinned against a REAL payment in `tests/send.rs`.
mod common;
#[path = "common/stub.rs"]
mod stub;
use std::cell::RefCell;
use wallet::city::{self, CityError, Source};
use wallet::inclusion::PaymentWatch;
use wallet::keys::{Address, Keys};
use wallet::pair::PairAddress;
use wallet::store::{Kdf, Spend, SpendMark, Store, TreeBlock};
use wallet::submit::{confirm, plan_spend, submit, Confirmation, Inclusion, SubmitError, Transport, TransportError};

#[derive(Default)]
struct Stub {
    got: RefCell<Vec<Vec<u8>>>,
    reject: Option<String>,
    down: bool,
    included: bool,
}
impl Transport for Stub {
    fn submit(&self, wire: &[u8]) -> Result<(), TransportError> {
        if self.down {
            return Err(TransportError::Unreachable("connection refused".into()));
        }
        if let Some(r) = &self.reject {
            return Err(TransportError::Rejected(r.clone()));
        }
        self.got.borrow_mut().push(wire.to_vec());
        Ok(())
    }
    fn is_included(&self, _: &[u8]) -> Result<bool, TransportError> {
        if let Some(r) = &self.reject {
            return Err(TransportError::Rejected(r.clone()));
        }
        if self.down {
            return Err(TransportError::Unreachable("connection refused".into()));
        }
        Ok(self.included)
    }
}

fn setup(name: &str) -> (std::path::PathBuf, std::path::PathBuf, Store, Vec<u8>, [u8; 32]) {
    let d = std::env::temp_dir().join(format!("agc-submit-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let addr = Address { pk: [1u8; 32], pk_d: [2u8; 32] };
    let s = Store::create(&d.join("w.agcw"), "pw", Kdf::TESTING, &[7u8; 16], agc_constants::Network::MainNet, &addr, true).unwrap();
    let mut wire = vec![0xAAu8; 32];
    let nf = [0x5Cu8; 32];
    wire.extend_from_slice(&nf);
    wire.resize(wallet::send::wire_size(), 9);
    // The two output commitments (bytes 64..128): two different field elements.
    wire[96..128].copy_from_slice(&[0x0A; 32]);
    // A payment file is `.agcpay`: since Story 22.14 the archive keeps a payment under its own name and lists only `.agcpay` files, so a `pay.bin` was
    // archived where `archive::list` never shows it (owed run, 2026-12-10; the wallet itself archives only outbox files, which are `.agcpay`).
    let pay = d.join("pay.agcpay");
    std::fs::write(&pay, &wire).unwrap();
    (d, pay, s, wire, nf)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Story 21.19: the spends a scanned block shows, one for each nullifier (the commitments are stand-ins: no note of these stores is spent).
fn spends_of(nullifiers: &[[u8; 32]]) -> Vec<Spend> {
    nullifiers.iter().map(|nf| Spend { commitment: nf.map(|b| !b), nullifier: *nf }).collect()
}

/// Story 21.19: what the wallet's own scan records when block `height` lists `nullifiers` (the blocks below it that the store does not hold are empty).
fn scan_saw_spend(s: &mut Store, height: u64, nullifiers: &[[u8; 32]]) {
    for h in s.last_scanned_height() + 1..height {
        s.apply_scanned_block(h, &[h as u8; 32], &[]).unwrap();
    }
    s.apply_scanned_block_spending(height, &[height as u8; 32], &[], None, &spends_of(nullifiers)).unwrap();
}

/// Story 21.9: ONE block of a scan that keeps a tree, block `height`, whose leaves (the first at tree index `first_index`) are `leaves` and which lists
/// `listed`: the wallet's payment `wire` is matched against them, as `scan::sync` does it. The blocks below that the store does not hold are empty.
fn scan_tree_block(s: &mut Store, wire: &[u8], height: u64, hash: [u8; 32], first_index: u64, leaves: &[[u8; 32]], listed: &[[u8; 32]]) {
    let mut h = wallet::hash::Hasher::new().unwrap();
    let mut watch = PaymentWatch::default();
    assert!(watch.add(wire, std::path::Path::new("pay.bin")));
    for below in s.last_scanned_height() + 1..height {
        let tree = TreeBlock { hasher: &mut h, first_index, leaves: &[], genesis_leaf: None };
        s.apply_scanned_block_spending(below, &[below as u8; 32], &[], Some(tree), &[]).unwrap();
    }
    let matches = watch.match_block(first_index, leaves, listed);
    let tree = TreeBlock { hasher: &mut h, first_index, leaves, genesis_leaf: None };
    s.apply_scanned_block_matching(height, &hash, &[], Some(tree), &spends_of(listed), &matches, "").unwrap();
}

/// The wallet's scan goes on to block `tip` and its tree's root is found equal to a node's there.
fn checked_to(s: &mut Store, tip: u64) {
    s.set_last_scanned_height(tip).unwrap();
    s.mark_tree_verified().unwrap();
}

/// The two output commitments of a one-input payment (751 B, or 1,551 B for a first payment).
fn outputs_of(wire: &[u8]) -> [[u8; 32]; 2] {
    [wire[64..96].try_into().unwrap(), wire[96..128].try_into().unwrap()]
}

/// Story 21.9: block `height` of the wallet's checked scan holds `wire`'s two outputs side by side and lists `nullifiers`; the wallet then stands 1,440
/// blocks past it.
fn scan_saw_payment(s: &mut Store, wire: &[u8], height: u64, nullifiers: &[[u8; 32]]) {
    scan_tree_block(s, wire, height, [height as u8; 32], 0, &outputs_of(wire), nullifiers);
    checked_to(s, height + 1_440);
}

/// Story 18.4 (DR-19): a node's "a different payment of this coin was mined at block 7" with evidence that holds together (a header for block 7 that does not
/// place `wire`), and the wallet's own copy of block 7 being that very block (`scanned`) or another (`!scanned`). The store scans empty blocks 1..=7 and
/// stands at block 2,000. Story 21.19: its block 7 lists the nullifiers `seen`, which the scan records.
fn superseded_claim(s: &mut Store, wire: &[u8], scanned: bool, seen: &[[u8; 32]]) -> wallet::submit::NodeClaim {
    use wallet::evidence::{check, forge_for_test, Listed};
    use wallet::submit::{EvidenceState, NodeClaim};
    let mut e = forge_for_test(0x29, wire, 2, 4);
    e.listed = Listed::NotInBlock;
    let checked = check(&e, wire, 0x29).expect("the evidence holds together");
    assert_eq!(checked.height, 7);
    for h in 1..=7u64 {
        let mut hash = [h as u8; 32];
        if h == 7 {
            hash = if scanned { e.block_hash } else { [0xEE; 32] };
        }
        let spends = if h == 7 { spends_of(seen) } else { Vec::new() };
        s.apply_scanned_block_spending(h, &hash, &[], None, &spends).unwrap();
    }
    // Story 21.4: the wallet has scanned as far as the node's tip, so by its own tip too the block is deep enough.
    s.set_last_scanned_height(2_000).unwrap();
    NodeClaim { height: Some(7), tip_height: Some(2_000), needed_depth: Some(1_440), block_hash: Some(e.block_hash), evidence: EvidenceState::Consistent(e, checked), ..NodeClaim::bare(Inclusion::Superseded) }
}

#[test]
fn submit_sends_exactly_the_bytes_on_disk() {
    let (_d, pay, _s, wire, _) = setup("bytes");
    let t = Stub::default();
    submit(&pay, &t, None).unwrap();
    assert_eq!(t.got.borrow().as_slice(), &[wire]);
    assert!(pay.exists());
}

/// The four lengths of a payment (751 and 1,551 B with one input, 793 and 1,593 B with two; the long ones are a first payment, which carries the handshake) are all
/// payments, and the nullifier of each is read from the place its layout puts it: bytes 32..64 for one input, and both at 32..96 for two.
#[test]
fn a_first_payment_is_a_payment_and_each_length_is_read_by_its_own_layout() {
    use wallet::pair_pay::{WIRE_LEN, WIRE_LEN_FIRST, WIRE_LEN_TWO, WIRE_LEN_TWO_FIRST};
    for (len, two) in [(WIRE_LEN, false), (WIRE_LEN_FIRST, false), (WIRE_LEN_TWO, true), (WIRE_LEN_TWO_FIRST, true)] {
        let (d, _pay, mut s, _, _) = setup(&format!("len-{len}"));
        let mut wire = vec![9u8; len];
        wire[32..64].copy_from_slice(&[0x1A; 32]);
        if two {
            wire[64..96].copy_from_slice(&[0x1B; 32]);
        }
        let pay = d.join("len.bin");
        std::fs::write(&pay, &wire).unwrap();
        let t = Stub::default();
        submit(&pay, &t, None).unwrap();
        assert_eq!(t.got.borrow().as_slice(), &[wire.clone()], "{len} B is offered whole");
        assert_eq!(confirm(&pay, &t, &mut s).unwrap(), Confirmation::NotYet, "{len} B is judged, not refused as no payment");
    }
    // The old lengths are no payment now: 778 B and 822 B.
    let (_d, pay, _s, _, _) = setup("old-len");
    for old in [778usize, 822] {
        std::fs::write(&pay, vec![9u8; old]).unwrap();
        assert!(matches!(submit(&pay, &Stub::default(), None), Err(SubmitError::NotAPayment(_, n, _)) if n == old));
    }
}

#[test]
fn a_rejection_is_surfaced_verbatim() {
    let (_d, pay, mut s, _, _) = setup("reject");
    let reason = "nullifier already spent (block 41): Rejected, 0x1f";
    let t = Stub { reject: Some(reason.into()), ..Default::default() };
    let e = submit(&pay, &t, None).unwrap_err();
    assert!(matches!(e, SubmitError::Rejected(_)));
    assert_eq!(e.to_string(), reason);
    assert!(pay.exists() && s.spent_nullifiers().is_empty());
    let _ = &mut s;
}

/// ⭐ Story 21.19 and Story 21.9 (D-835): no answer about the payment marks a note spent or moves it. It moves on the wallet's own record of its two
/// outputs, deep enough below the wallet's own tip, whatever the node says; a node's "included", and even the scan's record of the SPEND alone, are not
/// that record.
#[test]
fn only_an_included_payment_marks_the_note_spent() {
    let (d, pay, mut s, wire, nf) = setup("confirm");
    let t = Stub::default();
    assert_eq!(confirm(&pay, &t, &mut s).unwrap(), Confirmation::NotYet);
    assert!(s.spent_nullifiers().is_empty() && pay.exists());
    let says_included = Stub { included: true, ..Default::default() };
    let held = confirm(&pay, &says_included, &mut s).unwrap();
    assert!(matches!(&held, Confirmation::Held(why) if why.contains("own scan has no record of it") && why.contains("agc-wallet scan") && why.contains("does not mean it was not included")), "{held:?}");
    assert!(s.spent_nullifiers().is_empty() && pay.exists() && archived_files(&d).is_empty(), "the node's word spends nothing and moves nothing");
    scan_saw_spend(&mut s, 1, &[nf]);
    assert_eq!(confirm(&pay, &t, &mut s).unwrap(), Confirmation::NotYet);
    assert!(matches!(confirm(&pay, &says_included, &mut s).unwrap(), Confirmation::Held(why) if why.contains("spent in block 1")), "a spend mark is no record of the payment");
    assert!(pay.exists() && archived_files(&d).is_empty());
    // The block is read again, and this time the match is made: it holds the two outputs. One block short of the depth, nothing moves.
    s.rollback_to(0).unwrap();
    scan_tree_block(&mut s, &wire, 1, [1; 32], 0, &outputs_of(&wire), &[nf]);
    checked_to(&mut s, 1_440);
    assert_eq!(confirm(&pay, &says_included, &mut s).unwrap(), Confirmation::NotYet);
    assert!(pay.exists());
    // Deep enough: the record decides, though this node does not call the payment included.
    checked_to(&mut s, 1_441);
    assert_eq!(confirm(&pay, &t, &mut s).unwrap(), Confirmation::Included);
    assert!(s.spent_nullifiers().contains(&hex(&nf)));
    assert_eq!(s.spend_mark(&nf), Some(SpendMark::At(1)), "the mark is the scan's, at its block");
    // Story 16.6 (D-803 2a): the file left the outbox for the ARCHIVE, byte for byte, with the node's answer beside it. It is never deleted.
    assert!(!pay.exists());
    let archived = archived_files(&d);
    assert_eq!(archived.len(), 1, "{archived:?}");
    assert_eq!(std::fs::read(&archived[0]).unwrap(), wire);
    let record: serde_json::Value = serde_json::from_str(&common::plain_record(&archived[0].with_extension("json"))).unwrap();
    assert_eq!((record["outcome"].as_str(), record["claims"][0]["said"].as_str()), (Some("included"), Some("not_yet")), "the node's word is kept as its word");
    assert_eq!((record["scan"]["record"].as_str(), record["scan"]["height"].as_u64(), record["scan"]["depth"].as_u64()), (Some("included"), Some(1), Some(1_440)));
}

/// The files in the archive beside `dir`'s payment (`d/archive`, since the test's payment is not in a directory called `outbox`).
fn archived_files(d: &std::path::Path) -> Vec<std::path::PathBuf> {
    wallet::archive::list(&d.join("archive"), None).unwrap().into_iter().map(|a| a.path).collect()
}

#[test]
fn an_unreachable_node_keeps_the_payment_and_it_can_be_submitted_again() {
    let (_d, pay, mut s, wire, _) = setup("down");
    let down = Stub { down: true, ..Default::default() };
    assert!(matches!(submit(&pay, &down, None), Err(SubmitError::Unreachable(_))));
    assert!(matches!(confirm(&pay, &down, &mut s), Err(SubmitError::Unreachable(_))));
    assert!(pay.exists() && s.spent_nullifiers().is_empty());
    let up = Stub::default();
    submit(&pay, &up, None).unwrap();
    assert_eq!(up.got.borrow()[0], wire);
}

#[test]
fn a_double_spend_refusal_leaves_the_store_consistent() {
    let (d, pay, mut s, _, nf) = setup("double");
    s.mark_spent(&nf).unwrap();
    let t = Stub { reject: Some("note already spent".into()), ..Default::default() };
    assert_eq!(submit(&pay, &t, None).unwrap_err().to_string(), "note already spent");
    assert_eq!(s.spent_nullifiers().len(), 1);
    // A fresh process sees the same store: nothing was corrupted or lost.
    drop(s); // Story 18.5: one process holds a store at a time
    let s2 = Store::open(&d.join("w.agcw"), "pw").unwrap();
    assert!(s2.spent_nullifiers().contains(&hex(&nf)));
    assert!(pay.exists());
}

#[test]
fn a_file_that_is_not_a_payment_is_refused_and_nothing_is_offered_or_spent() {
    let (_d, pay, mut s, wire, _) = setup("short");
    let size = wallet::send::wire_size();
    for bad in [wire[..10].to_vec(), wire[..64].to_vec(), wire[..size - 1].to_vec(), [wire.clone(), vec![0]].concat()] {
        std::fs::write(&pay, &bad).unwrap();
        let t = Stub { included: true, ..Default::default() };
        assert!(matches!(submit(&pay, &t, None), Err(SubmitError::NotAPayment(_, n, m)) if n == bad.len() && m == size));
        assert!(matches!(confirm(&pay, &t, &mut s), Err(SubmitError::NotAPayment(..))));
        assert!(t.got.borrow().is_empty() && s.spent_nullifiers().is_empty() && pay.exists());
    }
}

/// A real recipient: the pair address of a fixed seed (a valid `pk`, `pk_d` and ML-KEM-512 encapsulation key, so that its text parses).
fn who() -> PairAddress {
    let mut h = wallet::hash::Hasher::new().unwrap();
    Keys::from_entropy(&[3u8; 32], agc_constants::Network::MainNet, &mut h).unwrap().pair_address().clone()
}

#[test]
fn spend_publishes_the_default_and_warns() {
    let p = plan_spend(Some(7), None, who(), 100, 5).unwrap();
    assert_eq!(p.request.city, 7);
    assert_eq!(p.chosen.source, Source::Default);
    assert_eq!(p.warning, city::LINKABILITY_WARNING);
}

#[test]
fn spend_publishes_the_override_not_the_default() {
    let p = plan_spend(Some(7), Some(9), who(), 100, 5).unwrap();
    assert_eq!(p.request.city, 9);
    assert_eq!(p.chosen.source, Source::Override);
}

#[test]
fn spend_with_no_city_is_refused() {
    assert!(matches!(plan_spend(None, None, who(), 100, 5), Err(CityError::NoCityChosen)));
    assert!(matches!(plan_spend(None, Some(28_414), who(), 100, 5), Err(CityError::NotOnRoster(_))));
}

fn run_cli(wallet: &std::path::Path, args: &[&str]) -> (bool, String, String) {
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

#[test]
fn the_send_command_settles_the_city_first_and_refuses_without_one() {
    let (d, _pay, s, _, _) = setup("cli");
    drop(s); // Story 18.5: one process holds a store at a time
    let to = who().to_text(agc_constants::Network::MainNet);
    let roster = city::Roster::embedded().unwrap();
    let line = |i: u32| format!("This payment publishes the city: {}", roster.get(i).unwrap().describe());
    const NOT_SENT: &str = "Nothing was sent";
    // No default, no override: refused with the city message, before anything else.
    let (ok, out, err) = run_cli(&d.join("w.agcw"), &["send", "--to", &to, "--amount", "10"]);
    assert!(!ok && err.contains(city::NO_CITY_MESSAGE) && !out.contains("publishes the city"), "{out} {err}");
    // An override alone is enough, and prints the short warning.
    let (ok, out, err) = run_cli(&d.join("w.agcw"), &["send", "--to", &to, "--amount", "10", "--city", "5"]);
    assert!(out.contains(&line(5)) && out.contains(city::OVERRIDE_WARNING), "{out}");
    // ...and the command says nothing was sent, with a failing exit, never a success it did not earn.
    assert!(!ok && err.contains(NOT_SENT), "{out} {err}");
    // The default is used, with the full D-49 warning, when no override is given.
    Store::open(&d.join("w.agcw"), "pw").unwrap().set_default_city(6).unwrap();
    let (ok, out, err) = run_cli(&d.join("w.agcw"), &["send", "--to", &to, "--amount", "10"]);
    assert!(out.contains(&line(6)) && out.contains(city::LINKABILITY_WARNING), "{out}");
    assert!(!ok && err.contains(NOT_SENT), "{out} {err}");
    // Both: the override wins, with the override's warning, and the default's city is not what is printed.
    let (ok, out, err) = run_cli(&d.join("w.agcw"), &["send", "--to", &to, "--amount", "10", "--city", "5"]);
    assert!(out.contains(&line(5)) && !out.contains(&line(6)) && out.contains(city::OVERRIDE_WARNING) && !out.contains(city::LINKABILITY_WARNING), "{out}");
    assert!(!ok && err.contains(NOT_SENT), "{out} {err}");
    // An override off the roster is refused before any city is printed, default or not.
    let (ok, out, _) = run_cli(&d.join("w.agcw"), &["send", "--to", &to, "--amount", "10", "--city", "28414"]);
    assert!(!ok && !out.contains("publishes the city"), "{out}");
    // A zero amount is refused.
    let (ok, _, err) = run_cli(&d.join("w.agcw"), &["send", "--to", &to, "--amount", "0", "--city", "5"]);
    assert!(!ok && err.contains("greater than zero"), "{err}");
    // A repeated --city is refused rather than letting the last one silently decide the published city.
    let (ok, out, err) = run_cli(&d.join("w.agcw"), &["send", "--to", &to, "--amount", "10", "--city", "5", "--city", "9"]);
    assert!(!ok && err.contains("--city given twice") && !out.contains("publishes the city"), "{out} {err}");
    // A spend flag on another command is refused, never silently ignored.
    let (ok, _, err) = run_cli(&d.join("w.agcw"), &["address", "--city", "5"]);
    assert!(!ok && err.contains("apply only to send"), "{err}");
}

/// The real binary against a stub node. A let-go payment holds no coin, so a node that takes its bytes again (or already has them) leaves `send`
/// free to pay a second time, and the user is told. No other payment file gets the warning.
#[test]
fn an_accepted_submit_of_a_let_go_payment_warns_of_paying_twice() {
    use prost::Message;
    let (d, pay, s, _, _) = setup("let-go");
    drop(s); // Story 18.5: one process holds a store at a time
    let wallet = d.join("w.agcw");
    let outbox = wallet::route::outbox_dir(&wallet);
    std::fs::create_dir_all(&outbox).unwrap();
    let waiting = outbox.join("pay.agcpay");
    std::fs::rename(&pay, &waiting).unwrap();
    // `state` 0: the node knows nothing of the payment and takes it. 1: its pool holds THIS payment. 2: THIS payment is in block 9.
    let node = |state: i32| {
        stub::serve(std::sync::Arc::new(move |name: &str, _: &[u8]| {
            Ok(match name {
                "GetAgcPaymentStatus" => stub::StatusResp {
                    state,
                    included_height: if state == 2 { 9 } else { 0 },
                    tip_height: 9,
                    safe_depth: 1_440,
                    spent_by: if state == 2 { 1 } else { 0 },
                    pending_is: if state == 1 { 1 } else { 0 },
                }
                .encode_to_vec(),
                _ => Vec::new(),
            })
        }))
    };
    let submit_to = |file: &std::path::Path, state: i32| {
        let (ok, out, err) = run_cli(&wallet, &["submit", file.to_str().unwrap(), "--node", &node(state)]);
        assert!(ok, "{out} {err}");
        out
    };
    const WARNING: [&str; 2] = ["no coin of this wallet is held for this file", "paid twice"];

    let out = submit_to(&waiting, 0);
    assert!(out.contains("answer: accepted") && !WARNING.iter().any(|w| out.contains(w)), "a payment in the outbox: {out}");

    let let_go = wallet::route::abandon(&waiting, &outbox).unwrap();
    for (state, answer) in [(0, "answer: accepted"), (1, "already holds this payment, pending"), (2, "already holds this payment, in block 9")] {
        let out = submit_to(&let_go, state);
        assert!(out.contains(answer) && WARNING.iter().all(|w| out.contains(w)), "state {state}: {out}");
    }
}

/// The real binary against a node whose answer is lost after the bytes arrived, and against no node at all. Any error but a refusal may follow bytes sent
/// (the status question carries the whole payment), so `submit` never says the payment was not offered, and what it says follows from the file's place.
#[test]
fn a_submit_with_no_answer_never_says_the_payment_was_not_offered() {
    use prost::Message;
    let (d, pay, s, wire, _) = setup("no-answer");
    drop(s); // Story 18.5: one process holds a store at a time
    let wallet = d.join("w.agcw");
    let outbox = wallet::route::outbox_dir(&wallet);
    let refused = outbox.join("refused");
    let elsewhere = d.join("copy");
    for dir in [&outbox, &refused, &elsewhere] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let file_in = |dir: &std::path::Path, name: &str| {
        let f = dir.join(name);
        std::fs::copy(&pay, &f).unwrap();
        f
    };
    let marked = file_in(&outbox, "marked.agcpay");
    std::fs::write(outbox.join("marked.unanswered"), "offered, no answer\n").unwrap();
    let unmarked = file_in(&outbox, "unmarked.agcpay");
    let in_refused = file_in(&refused, "refused.agcpay");
    let let_go = wallet::route::abandon(&file_in(&outbox, "let-go.agcpay"), &outbox).unwrap();
    let copied = file_in(&elsewhere, "copied.agcpay");

    // A node that gets the bytes, with the question (`lose_status`) or with the offer, and drops the connection's stream instead of answering.
    let got = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Vec<u8>>::new()));
    let losing = |lose_status: bool| {
        let got = got.clone();
        stub::serve(std::sync::Arc::new(move |name: &str, bytes: &[u8]| {
            let asks = name == "GetAgcPaymentStatus";
            if asks && !lose_status {
                return Ok(stub::StatusResp { state: 0, tip_height: 9, safe_depth: 1_440, ..Default::default() }.encode_to_vec());
            }
            got.lock().unwrap().push(bytes.to_vec());
            panic!("the stub loses the answer to {name}")
        }))
    };
    // A port nothing listens on.
    let nobody = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();

    // (file, what is said, what is never said)
    let places: [(&std::path::Path, &[&str], &[&str]); 5] = [
        (&marked, &["may already be in the network", "nothing else is built until it is settled", "agc-wallet submit"], &["paid twice"]),
        (&unmarked, &["does not know whether the node has", "This wallet holds the coin it spends", "that is safe"], &["nothing else is built until"]),
        (&in_refused, &["does not know whether the node has", "This wallet holds the coin it spends", "that is safe"], &["nothing else is built until"]),
        (&let_go, &["does not know whether the node has", "no coin of this wallet is held for this file", "paid twice"], &["that is safe", "This wallet holds"]),
        (&copied, &["does not know whether the node has", "nothing is said here of whether this wallet holds", "could pay twice"], &["that is safe", "This wallet holds", "was let go"]),
    ];
    let mut wrong = Vec::new(); // every place and way of failing is tried before any is judged
    for (file, said, never) in places {
        for (how, node) in [("status lost", losing(true)), ("offer lost", losing(false)), ("no node", nobody.clone())] {
            let before = got.lock().unwrap().len();
            let marker = file.with_extension("unanswered").exists();
            let (ok, out, err) = run_cli(&wallet, &["submit", file.to_str().unwrap(), "--node", &node]);
            assert_eq!(got.lock().unwrap().len() - before, usize::from(how != "no node"), "control, {how}: the bytes arrived");
            let right = !ok && !err.contains("was not offered") && err.contains("did not answer") && said.iter().all(|w| err.contains(w)) && !never.iter().any(|w| err.contains(w));
            if !right {
                wrong.push(format!("{}, {how}: {out} {err}", file.file_name().unwrap().to_string_lossy()));
            }
            assert!(file.is_file() && file.with_extension("unanswered").exists() == marker, "{how}: nothing stored changes");
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(got.lock().unwrap().iter().all(|r| r.windows(wire.len()).any(|w| w == wire)), "control: each request carried the payment");

    // A copied file that a node takes is not told anything that the sentences above deny.
    let taking = stub::serve(std::sync::Arc::new(|name: &str, _: &[u8]| {
        Ok(if name == "GetAgcPaymentStatus" { stub::StatusResp { state: 0, tip_height: 9, ..Default::default() }.encode_to_vec() } else { Vec::new() })
    }));
    let (ok, out, err) = run_cli(&wallet, &["submit", copied.to_str().unwrap(), "--node", &taking]);
    assert!(ok && !out.contains("that is safe") && !out.contains("holds the coin"), "{out} {err}");

    // Where nothing can have been sent, it is still said so.
    let short = outbox.join("short.agcpay");
    std::fs::write(&short, &wire[..10]).unwrap();
    let (ok, out, err) = run_cli(&wallet, &["submit", short.to_str().unwrap(), "--node", &nobody]);
    assert!(!ok && err.contains("The payment was not offered"), "{out} {err}");
}

/// `confirm`'s crash claim: the store is saved before the outbox goes, so a crash between the two leaves the nullifier
/// recorded AND the file present. Re-running confirm must finish the job, not fail on the already-recorded spend.
#[test]
fn a_confirm_interrupted_after_the_store_save_completes_on_retry() {
    let (d, pay, mut s, wire, nf) = setup("confirm-crash");
    s.mark_spent(&nf).unwrap(); // a firm mark, as a store from before Story 21.19 holds one
    scan_saw_payment(&mut s, &wire, 1, &[nf]); // the state a crash after the scan's save and before the move leaves
    assert!(pay.exists());
    let t = Stub { included: true, ..Default::default() };
    assert_eq!(confirm(&pay, &t, &mut s).unwrap(), Confirmation::Included);
    assert!(!pay.exists() && archived_files(&d).len() == 1, "the retry finished the move");
    drop(s); // Story 18.5: one process holds a store at a time
    let reopened = Store::open(&d.join("w.agcw"), "pw").unwrap();
    assert_eq!(reopened.spent_nullifiers().iter().collect::<Vec<_>>(), vec![&hex(&nf)]);
}

/// ⭐ Story 16.6, the crash order: the spend is on disk FIRST (since Story 21.19, saved by the scan that saw it), then the payment moves. A move that cannot happen (here: a regular file where the archive
/// directory must be) leaves the spend recorded AND the payment in the outbox, as a crash between the two would; nothing is lost, and the next confirm,
/// once the way is clear, archives it.
#[test]
fn an_archive_that_cannot_be_written_leaves_the_payment_in_the_outbox_and_the_next_confirm_archives_it() {
    let (d, pay, mut s, wire, nf) = setup("archive-crash");
    scan_saw_payment(&mut s, &wire, 1, &[nf]);
    std::fs::write(d.join("archive"), b"in the way").unwrap();
    let t = Stub { included: true, ..Default::default() };
    assert!(matches!(confirm(&pay, &t, &mut s), Err(SubmitError::Io(_))));
    assert!(s.spent_nullifiers().contains(&hex(&nf)), "the store was saved first");
    drop(s); // Story 18.5: one process holds a store at a time
    let mut s = Store::open(&d.join("w.agcw"), "pw").unwrap();
    assert!(s.spent_nullifiers().contains(&hex(&nf)), "and it is on disk");
    assert_eq!(std::fs::read(&pay).unwrap(), wire, "the payment is still there, whole");
    std::fs::remove_file(d.join("archive")).unwrap();
    assert_eq!(confirm(&pay, &t, &mut s).unwrap(), Confirmation::Included);
    assert!(!pay.exists());
    assert_eq!(std::fs::read(&archived_files(&d)[0]).unwrap(), wire);
}

/// Story 16.6: a restore over the same directory keeps the outbox and the archive: the wallet file is recreated from the seed, and `payments_beside` (what
/// `list` and `restore` print) finds both again. (A restore onto another device has no archive and says so: `restore` prints it.)
#[test]
fn a_restore_over_the_same_directory_keeps_the_archive_and_the_outbox() {
    let (d, pay, mut s, wire, nf) = setup("restore-keeps");
    scan_saw_payment(&mut s, &wire, 1, &[nf]);
    let wallet_file = d.join("w.agcw");
    let t = Stub { included: true, ..Default::default() };
    assert_eq!(confirm(&pay, &t, &mut s).unwrap(), Confirmation::Included);
    // A second payment still waiting in the outbox (the real layout: `outbox/` beside the wallet file).
    let outbox = wallet::route::outbox_dir(&wallet_file);
    std::fs::create_dir_all(&outbox).unwrap();
    let waiting = outbox.join("aaaaaaaaaaaaaaaa.agcpay");
    std::fs::write(&waiting, vec![7u8; wallet::send::wire_size()]).unwrap();
    // The wallet file is lost and recreated from the same seed in the same directory.
    drop(s);
    std::fs::remove_file(&wallet_file).unwrap();
    let addr = Address { pk: [1u8; 32], pk_d: [2u8; 32] };
    let restored = Store::create(&wallet_file, "pw", Kdf::TESTING, &[7u8; 16], agc_constants::Network::MainNet, &addr, true).unwrap();
    // Story 22.14: the records are sealed under the wallet's key, which the seed derives: the restored wallet opens what the lost one wrote (owed run, 2026-12-10).
    let (pending, archived) = wallet::status::payments_beside(&wallet_file, Some(&restored.local_key().unwrap())).unwrap();
    assert_eq!(pending, vec![waiting.clone()]);
    assert_eq!(archived.len(), 1);
    assert_eq!(archived[0].outcome, "included");
    // Negative control: a directory with neither lists nothing.
    let (p2, a2) = wallet::status::payments_beside(&d.join("elsewhere").join("w.agcw"), None).unwrap();
    assert!(p2.is_empty() && a2.is_empty());
}

#[test]
fn a_confirm_time_rejection_is_verbatim_and_touches_nothing() {
    let (_d, pay, mut s, _, _) = setup("confirm-reject");
    let t = Stub { reject: Some("nullifier already in the spent set".into()), included: true, ..Default::default() };
    match confirm(&pay, &t, &mut s) {
        Err(SubmitError::Rejected(r)) => assert_eq!(r, "nullifier already in the spent set"),
        other => panic!("expected the verbatim rejection, got {other:?}"),
    }
    assert!(pay.exists() && s.spent_nullifiers().is_empty());
}

#[test]
fn an_included_confirm_is_on_disk_and_a_second_confirm_fails_harmlessly() {
    let (d, pay, mut s, wire, nf) = setup("confirm-disk");
    scan_saw_payment(&mut s, &wire, 1, &[nf]);
    let t = Stub { included: true, ..Default::default() };
    assert_eq!(confirm(&pay, &t, &mut s).unwrap(), Confirmation::Included);
    drop(s); // Story 18.5: one process holds a store at a time
    let mut s = Store::open(&d.join("w.agcw"), "pw").unwrap();
    assert!(s.spent_nullifiers().contains(&hex(&nf)));
    // The file is gone: a second confirm cannot read it, says so, and leaves the recorded spend as it was.
    assert!(matches!(confirm(&pay, &t, &mut s), Err(SubmitError::Io(_))));
    drop(s);
    assert_eq!(Store::open(&d.join("w.agcw"), "pw").unwrap().spent_nullifiers().len(), 1);
}

/// DW-234 (Story 3.3c): a `mark_spent` whose save fails leaves the in-memory store as it was, so a later save does not
/// persist a spend nobody wrote down, and a retry really retries. The save is made to fail without relying on permissions: the
/// store's temp file is created beside the wallet file, so the directory is swapped for a regular file, and swapped back.
#[test]
fn a_mark_spent_whose_save_fails_rolls_back_its_in_memory_insert() {
    let (d, _pay, mut s, _, nf) = setup("mark-rollback");
    let moved = d.with_file_name(format!("{}-moved", d.file_name().unwrap().to_string_lossy()));
    let break_dir = || {
        std::fs::rename(&d, &moved).unwrap();
        std::fs::write(&d, b"not a directory").unwrap();
    };
    let mend_dir = || {
        std::fs::remove_file(&d).unwrap();
        std::fs::rename(&moved, &d).unwrap();
    };
    break_dir();
    assert!(s.mark_spent(&nf).is_err(), "the save cannot succeed");
    assert!(s.spent_nullifiers().is_empty(), "the failed insert was put back");
    mend_dir();
    s.mark_spent(&nf).unwrap();
    assert_eq!(s.spent_nullifiers().iter().collect::<Vec<_>>(), vec![&hex(&nf)]);
    // A spend already recorded stays recorded when a later save fails (the rollback removes only what THIS call inserted).
    break_dir();
    assert!(s.mark_spent(&nf).is_err());
    assert!(s.spent_nullifiers().contains(&hex(&nf)));
    mend_dir();
}

/// Story 3.3c: a node whose answer breaks the protocol (`TransportError::Protocol`, e.g. "included" at height 0) is not a verdict
/// and not an inclusion: `confirm` keeps the outbox file and records no spend, and says the payment can be offered again.
#[test]
fn a_protocol_breaking_node_answer_at_confirm_touches_nothing() {
    struct Broken;
    impl Transport for Broken {
        fn submit(&self, _: &[u8]) -> Result<(), TransportError> {
            Err(TransportError::Protocol("unknown state 3".into()))
        }
        fn is_included(&self, _: &[u8]) -> Result<bool, TransportError> {
            Err(TransportError::Protocol("included at height 0 with its tip at 5000: inconsistent".into()))
        }
    }
    let (_d, pay, mut s, _, _) = setup("confirm-protocol");
    assert!(matches!(confirm(&pay, &Broken, &mut s), Err(SubmitError::Unreachable(r)) if r.contains("broke the protocol")));
    assert!(pay.exists() && s.spent_nullifiers().is_empty());
    assert!(matches!(submit(&pay, &Broken, None), Err(SubmitError::Unreachable(r)) if r.contains("broke the protocol")));
    assert!(pay.exists());
}

/// Story 21.9: what the wallet's checked scan records when its block 7, with hash `hash`, lists `listed` and holds none of `wire`'s outputs; it then
/// stands at block `tip`.
fn scan_saw_lost(s: &mut Store, wire: &[u8], hash: [u8; 32], listed: &[[u8; 32]], tip: u64) {
    scan_tree_block(s, wire, 7, hash, 0, &[[0x0B; 32], [0x0C; 32]], listed);
    checked_to(s, tip);
}

/// Story 3.3d, DW-271: a payment whose note was spent by a DIFFERENT payment is `Superseded`, not `Included`. The note is recorded as spent (since
/// Story 21.19, by the scan that saw it) and the file still goes (it can never be mined), but the verdict says the payment did not arrive.
/// ⭐ Story 21.9: on the wallet's own record of a block that lists the nullifier and holds neither output, deep enough; no node need say so.
#[test]
fn a_payment_that_lost_is_superseded_and_the_note_is_still_recorded_spent() {
    use wallet::submit::settle;
    let (_d, pay, mut s, wire, nf) = setup("superseded");
    scan_saw_lost(&mut s, &wire, [7; 32], &[nf], 8);
    let nothing = || wallet::submit::NodeClaim::bare(Inclusion::NotYet);
    assert_eq!(settle(&pay, &wire, &[nf], vec![nothing()], &mut s).unwrap().confirmation, Confirmation::NotYet);
    assert!(pay.exists() && s.spent_nullifiers().len() == 1 && s.superseded_nullifiers().is_empty(), "a shallow record changes nothing beyond the scan's own");
    checked_to(&mut s, 2_000);
    assert_eq!(settle(&pay, &wire, &[nf], vec![nothing()], &mut s).unwrap().confirmation, Confirmation::Superseded);
    assert!(s.spent_nullifiers().contains(&hex(&nf)), "the note is spent, whoever spent it");
    assert_eq!(s.spend_mark(&nf), Some(SpendMark::At(7)), "on the scan's own record, at the block that showed it");
    assert!(s.superseded_nullifiers().is_empty(), "no mark rests on a node's word");
    // Story 16.6: not kept in the outbox (it can never be mined, so it must not pin its note), but NOT deleted either.
    assert!(!pay.exists());
    // Story 22.14: the record is sealed under the wallet's key (owed run, 2026-12-10).
    let archived = wallet::archive::list(&_d.join("archive"), Some(&s.local_key().unwrap())).unwrap();
    assert_eq!(archived.len(), 1);
    assert_eq!((archived[0].outcome.as_str(), archived[0].height), ("superseded", Some(7)), "archived with the record, not deleted");
}

/// ⭐ **Story 18.4, I/O rows S1 and S2 (DR-19).** A "superseded" claim whose evidence does not name a block the wallet scanned sets NO mark and leaves the
/// payment in the outbox: a bare word (no evidence at all), a block the wallet holds with another hash, a block it never scanned. NEGATIVE CONTROL: the same
/// claim over the wallet's own block sets the mark. And `rescan` clears the mark (the note is counted again once found), leaving an "included" spend alone.
#[test]
fn a_superseded_mark_needs_evidence_that_names_the_note() {
    use wallet::submit::{settle, EvidenceState};
    // (a) no evidence at all (a transport that serves none): not acted on.
    // Story 21.19: in (a) and (b) the scan HAS recorded the spend, so only the evidence holds the payment.
    let (_d, pay, mut s, wire, nf) = setup("sup-bare");
    let mut bare = superseded_claim(&mut s, &wire, true, &[nf]);
    bare.evidence = EvidenceState::NotOffered;
    let out = settle(&pay, &wire, &[nf], vec![bare], &mut s).unwrap();
    assert!(matches!(&out.confirmation, Confirmation::EvidenceFails(w) if w.contains("no evidence")), "{:?}", out.confirmation);
    assert!(pay.exists() && s.spent_nullifiers().len() == 1 && s.superseded_nullifiers().is_empty(), "nothing set; the payment stays in the outbox");
    // (b) evidence for a block that is not the wallet's block at that height.
    let (_d, pay, mut s, wire, nf) = setup("sup-other-block");
    let other = superseded_claim(&mut s, &wire, false, &[nf]);
    let out = settle(&pay, &wire, &[nf], vec![other], &mut s).unwrap();
    assert!(matches!(&out.confirmation, Confirmation::EvidenceFails(w) if w.contains("not the block this wallet scanned")), "{:?}", out.confirmation);
    assert!(pay.exists() && s.spent_nullifiers().len() == 1 && s.superseded_nullifiers().is_empty());
    // (c) a block the wallet never scanned.
    let (_d, pay, mut s, wire, nf) = setup("sup-unscanned");
    let mut unscanned = superseded_claim(&mut s, &wire, true, &[nf]);
    s.rollback_to(3).unwrap();
    unscanned.height = Some(7);
    let out = settle(&pay, &wire, &[nf], vec![unscanned], &mut s).unwrap();
    assert!(matches!(&out.confirmation, Confirmation::EvidenceFails(w) if w.contains("has not scanned block 7")), "{:?}", out.confirmation);
    assert!(pay.exists() && s.spent_nullifiers().is_empty());
    // (d) Story 21.19: the evidence is the wallet's own block, and the wallet's scan saw no spend of this coin in it: the node's word spends nothing.
    let (_d, pay, mut s, wire, nf) = setup("sup-not-seen");
    let claim = superseded_claim(&mut s, &wire, true, &[]);
    let out = settle(&pay, &wire, &[nf], vec![claim], &mut s).unwrap();
    assert!(matches!(&out.confirmation, Confirmation::Held(w) if w.contains("a different payment") && w.contains("own scan has no record of it")), "{:?}", out.confirmation);
    assert!(pay.exists() && s.spent_nullifiers().is_empty());
    // (e) The scan saw the spend in ANOTHER block than the node names.
    let (_d, pay, mut s, wire, nf) = setup("sup-elsewhere");
    let claim = superseded_claim(&mut s, &wire, true, &[]);
    s.rollback_to(7).unwrap();
    scan_saw_spend(&mut s, 9, &[nf]);
    s.set_last_scanned_height(2_000).unwrap();
    let out = settle(&pay, &wire, &[nf], vec![claim], &mut s).unwrap();
    assert!(matches!(&out.confirmation, Confirmation::Held(w) if w.contains("spent in block 9")), "{:?}", out.confirmation);
    assert!(pay.exists());
    // (f) Story 21.9, the residue that went: the evidence is the wallet's own block and the wallet saw the coin spent in it, but the wallet never matched
    // that block against this payment, so nothing says the block does not hold it.
    let (_d, pay, mut s, wire, nf) = setup("sup-residue");
    let claim = superseded_claim(&mut s, &wire, true, &[nf]);
    let out = settle(&pay, &wire, &[nf], vec![claim], &mut s).unwrap();
    assert!(matches!(&out.confirmation, Confirmation::Held(w) if w.contains("spent in block 7") && w.contains("rescan")), "{:?}", out.confirmation);
    assert!(pay.exists());
    // Negative control + S2: the wallet's record of its own block 7, with the spend and without the outputs: the payment is archived.
    let (_d, pay, mut s, wire, nf) = setup("sup-control");
    let ok = superseded_claim(&mut Store::create(&_d.join("claim-only.agcw"), "pw", Kdf::TESTING, &[7u8; 16], agc_constants::Network::MainNet, &Address { pk: who().pk, pk_d: who().pk_d }, true).unwrap(), &wire, true, &[nf]);
    let wallet::submit::EvidenceState::Consistent(e, _) = &ok.evidence else { panic!("the claim carries evidence") };
    scan_saw_lost(&mut s, &wire, e.block_hash, &[nf], 2_000);
    assert_eq!(settle(&pay, &wire, &[nf], vec![ok], &mut s).unwrap().confirmation, Confirmation::Superseded);
    assert!(s.spent_nullifiers().contains(&hex(&nf)));
    // `rescan` clears a "superseded" mark a store from before Story 21.19 holds and (a rollback) the mark the scan made; a firm one stays.
    let (firm, old_word) = ([0x77u8; 32], [0x66u8; 32]);
    s.mark_spent(&firm).unwrap();
    s.mark_superseded(&old_word).unwrap();
    let r = s.rescan(0).unwrap();
    assert_eq!(r.superseded_cleared, 1);
    assert!(!s.spent_nullifiers().contains(&hex(&old_word)) && s.superseded_nullifiers().is_empty(), "the word's mark is gone");
    assert!(!s.spent_nullifiers().contains(&hex(&nf)), "and the scan's mark with its block: the next scan learns it again");
    assert!(s.spent_nullifiers().contains(&hex(&firm)), "a firm spend stays");
    // A firm mark over a "superseded" one makes it firm: a rescan no longer clears it.
    s.mark_superseded(&nf).unwrap();
    s.mark_spent(&nf).unwrap();
    assert!(s.superseded_nullifiers().is_empty());
    assert_eq!(s.rescan(0).unwrap().superseded_cleared, 0);
    assert!(s.spent_nullifiers().contains(&hex(&nf)));
}

/// A transport written before DW-271 (only `is_included`) still works: the default `inclusion` knows nothing it did not say.
#[test]
fn a_transport_that_only_knows_is_included_never_claims_a_payment_lost() {
    let t = Stub { included: true, ..Default::default() };
    assert_eq!(t.inclusion(&[0u8; 8]).unwrap(), Inclusion::Included);
    let t = Stub::default();
    assert_eq!(t.inclusion(&[0u8; 8]).unwrap(), Inclusion::NotYet);
}

/// A two-input (793 B, or 1,593 B for a first payment) payment is asked about by its FIRST nullifier only (DW-951). ⭐ Story 21.9: the scan judges BOTH. "Included" is the two outputs
/// seen, and the block that holds them spends both notes; "superseded" is EITHER nullifier listed by a block without the outputs, the second one the
/// status question never names included, and only the listed note is marked.
#[test]
fn a_two_input_payment_marks_spent_exactly_what_the_claim_covers() {
    use wallet::submit::settle;
    let (a, b) = ([0x1Au8; 32], [0x1Bu8; 32]);
    let two = |d: &std::path::Path| {
        let mut wire = vec![9u8; wallet::pair_pay::WIRE_LEN_TWO];
        wire[32..64].copy_from_slice(&a);
        wire[64..96].copy_from_slice(&b);
        wire[128..160].copy_from_slice(&[0x0A; 32]);
        let pay = d.join("two.agcpay"); // `.agcpay`, as `setup`'s (owed run, 2026-12-10)
        std::fs::write(&pay, &wire).unwrap();
        (pay, wire)
    };
    let archived = |d: &std::path::Path, wire: &[u8]| wallet::archive::list(&d.join("archive"), None).unwrap().iter().any(|x| std::fs::read(&x.path).unwrap() == wire);
    let spent = |s: &Store| s.spent_nullifiers().iter().cloned().collect::<Vec<_>>();
    // Included: the two-input outputs sit at bytes 96..160.
    let (d, _pay, mut s, _, _) = setup("two-inc");
    let (pay, wire) = two(&d);
    scan_tree_block(&mut s, &wire, 1, [1; 32], 0, &[wire[96..128].try_into().unwrap(), wire[128..160].try_into().unwrap()], &[a, b]);
    checked_to(&mut s, 1_441);
    let out = settle(&pay, &wire, &[a, b], vec![wallet::submit::NodeClaim::bare(Inclusion::NotYet)], &mut s).unwrap();
    assert_eq!(out.confirmation, Confirmation::Included);
    assert_eq!(spent(&s), vec![hex(&a), hex(&b)]);
    assert!(!pay.exists() && archived(&d, &wire), "archived whole");
    // Superseded, by each of the two coins on its own.
    for (coin, name) in [(a, "two-sup-a"), (b, "two-sup-b")] {
        let (d, _pay, mut s, _, _) = setup(name);
        let (pay, wire) = two(&d);
        scan_saw_lost(&mut s, &wire, [7; 32], &[coin], 1_447);
        let out = settle(&pay, &wire, &[a, b], vec![wallet::submit::NodeClaim::bare(Inclusion::NotYet)], &mut s).unwrap();
        assert_eq!(out.confirmation, Confirmation::Superseded, "{name}");
        assert_eq!(spent(&s), vec![hex(&coin)], "{name}: only the coin a block listed is spent");
        assert!(!pay.exists() && archived(&d, &wire), "{name}: archived whole");
    }
}

/// An earlier node's recorded word is never overwritten: the same payment archived again keeps the first record and writes a numbered sibling.
#[test]
fn a_second_record_for_the_same_payment_never_overwrites_the_first() {
    let (d, pay, mut s, wire, _) = setup("record-twice");
    let said = |who: &str| wallet::submit::NodeClaim { node: who.into(), ..wallet::submit::NodeClaim::bare(Inclusion::Included) };
    let dir = d.join("archive");
    let first = wallet::archive::file_into(&pay, &wire, &dir, "included", &[said("first-node")], None).unwrap();
    std::fs::write(&pay, &wire).unwrap();
    wallet::archive::file_into(&pay, &wire, &dir, "included", &[said("second-node")], None).unwrap();
    let read = |p: std::path::PathBuf| std::fs::read_to_string(p).unwrap();
    assert!(read(first.with_extension("json")).contains("first-node"), "the first record is untouched");
    let sibling = dir.join(format!("{}.1.json", first.file_stem().unwrap().to_string_lossy()));
    assert!(read(sibling).contains("second-node"));
    let _ = &mut s;
}

/// Story 22.11 (rewritten from `a_second_node_that_cannot_back_its_word_or_contradicts_the_first_holds_the_archive`, which asserted `held_reason`'s arms over two
/// claims): a settle rests on ONE node's claim, and no claim holds the archive of a payment the wallet's own scan recorded, whatever evidence it brings and
/// whichever fate it names (Story 21.9). A second node is never asked, so a second claim is refused.
#[test]
fn a_node_claim_that_cannot_back_its_word_or_contradicts_the_record_never_holds_the_archive() {
    use wallet::submit::{settle, EvidenceState, NodeClaim};
    let claim = |i: Inclusion, ev: EvidenceState| NodeClaim { evidence: ev, ..NodeClaim::bare(i) };
    let cases: Vec<(&str, Inclusion, EvidenceState)> = vec![
        ("sends no evidence", Inclusion::Included, EvidenceState::Missing),
        ("its evidence fails", Inclusion::Included, EvidenceState::Failed("bad".into())),
        ("says superseded, over an included record", Inclusion::Superseded, EvidenceState::NotOffered),
        ("says what the record says, with no evidence to check", Inclusion::Included, EvidenceState::NotOffered),
    ];
    for (i, (name, inc, ev)) in cases.into_iter().enumerate() {
        let (_d, pay, mut s, wire, nf) = setup(&format!("held-reason-{i}"));
        // Story 21.9: the scan has recorded the payment, so the record alone decides.
        scan_saw_payment(&mut s, &wire, 1, &[nf]);
        let out = settle(&pay, &wire, &[nf], vec![claim(inc, ev)], &mut s).unwrap();
        assert_eq!(out.confirmation, Confirmation::Included, "{name}");
        assert!(out.archived_at.is_some() && !pay.exists() && out.asked, "{name}: the record archives it");
        assert_eq!(s.spent_nullifiers().len(), 1, "{name}: the answer marks nothing");
    }
    // A superseded record is archived on one claim that says the same.
    let (_d, pay, mut s, wire, nf) = setup("held-reason-superseded");
    let one = superseded_claim(&mut Store::create(&_d.join("claim-only.agcw"), "pw", Kdf::TESTING, &[7u8; 16], agc_constants::Network::MainNet, &Address { pk: who().pk, pk_d: who().pk_d }, true).unwrap(), &wire, true, &[nf]);
    let wallet::submit::EvidenceState::Consistent(e, _) = &one.evidence else { panic!("the claim carries evidence") };
    scan_saw_lost(&mut s, &wire, e.block_hash, &[nf], 2_000);
    let out = settle(&pay, &wire, &[nf], vec![one], &mut s).unwrap();
    assert!(out.archived_at.is_some() && !pay.exists());
}

/// Story 22.11: `settle` holds exactly one claim. A second node is never asked about a payment, so a caller that hands it two has a bug the wallet refuses to
/// paper over.
/// (Story 22.11's review made the refusal an error, not a panic, on a public path: the test asserts the error by its words; owed run, 2026-12-10.)
#[test]
fn story_22_11_a_settle_with_two_claims_is_refused() {
    let (_d, pay, mut s, wire, nf) = setup("two-claims-refused");
    let one = wallet::submit::NodeClaim::bare(Inclusion::NotYet);
    let refused = wallet::submit::settle(&pay, &wire, &[nf], vec![one.clone(), one], &mut s);
    assert!(matches!(&refused, Err(SubmitError::Io(why)) if why.contains("a second node is never asked about a payment")), "{:?}", refused.err());
    assert!(pay.exists() && archived_files(&_d).is_empty(), "nothing is moved");
}

/// Story 21.4: in a wallet that keeps a note tree, blocks above the last CHECKED one (a scan cut short) count for no depth. NEGATIVE CONTROL: once the tree is
/// checked at the later block, the same claim is archived.
#[test]
fn story_21_4_blocks_above_the_checked_one_are_not_counted_as_depth() {
    use wallet::submit::{settle_one, NodeClaim};
    struct Deep;
    impl Transport for Deep {
        fn submit(&self, _: &[u8]) -> Result<(), TransportError> {
            Ok(())
        }
        fn is_included(&self, _: &[u8]) -> Result<bool, TransportError> {
            Ok(true)
        }
        fn inclusion_report(&self, _: &[u8]) -> Result<NodeClaim, TransportError> {
            Ok(NodeClaim { height: Some(1), tip_height: Some(5_000), needed_depth: Some(1_440), ..NodeClaim::bare(Inclusion::Included) })
        }
    }
    let (_d, pay, mut s, wire, nf) = setup("checked-tip");
    scan_tree_block(&mut s, &wire, 1, [1; 32], 0, &outputs_of(&wire), &[nf]);
    scan_tree_block(&mut s, &wire, 2, [2; 32], 2, &[], &[]);
    s.mark_tree_verified().unwrap();
    // The scanned height runs on; the tree was last checked at block 2.
    s.set_last_scanned_height(5_000).unwrap();
    let held = settle_one(&pay, &Deep, &mut s).unwrap();
    let line = wallet::words::settled(&held);
    assert!(line.contains("this wallet's last checked block, 2 (it has scanned to block 5000;") && !line.contains("scanned tip"), "{line}");
    assert_eq!((held.confirmation, held.claims[0].scanned_tip, held.claims[0].unchecked_to), (Confirmation::NotYet, Some(2), Some(5_000)));
    assert!(pay.exists() && s.spent_nullifiers().len() == 1, "held: only the scan's own record is there");
    s.mark_tree_verified().unwrap();
    assert_eq!(confirm(&pay, &Deep, &mut s).unwrap(), Confirmation::Included);
    assert!(!pay.exists() && s.spent_nullifiers().contains(&hex(&nf)));
}

/// Story 22.11 (rewritten from `story_21_9_two_nodes_that_agree_but_not_with_the_record_hold_the_archive`): a node that names another block than the record's,
/// another hash, or the other fate does not hold the archive: the wallet's own record decides, and the line says what the node said that differs. (A
/// second node that could hold it is never asked.) NEGATIVE CONTROL: a node that says what the record says is archived the same.
#[test]
fn story_21_9_a_node_that_does_not_say_what_the_record_says_does_not_hold_the_archive() {
    use wallet::submit::{settle, NodeClaim};
    let at = |i: Inclusion, height: u64| NodeClaim { height: Some(height), ..NodeClaim::bare(i) };
    // Another block than the record's.
    let (_d, pay, mut s, wire, nf) = setup("219-other-block");
    scan_saw_payment(&mut s, &wire, 1, &[nf]);
    let out = settle(&pay, &wire, &[nf], vec![at(Inclusion::Included, 9)], &mut s).unwrap();
    assert!(out.archived_at.is_some() && !pay.exists() && out.confirmation == Confirmation::Included, "{:?}", out.confirmation);
    assert!(wallet::words::settled(&out).contains("names block 9"), "what the node said that differs is said");
    // The record's height under another block hash.
    let (_d, pay, mut s, wire, nf) = setup("219-other-hash");
    scan_saw_payment(&mut s, &wire, 1, &[nf]);
    let elsewhere = NodeClaim { block_hash: Some([9; 32]), ..at(Inclusion::Included, 1) };
    let out = settle(&pay, &wire, &[nf], vec![elsewhere], &mut s).unwrap();
    assert!(out.archived_at.is_some() && !pay.exists());
    let (_d, pay, mut s, wire, nf) = setup("219-control");
    scan_saw_payment(&mut s, &wire, 1, &[nf]);
    let out = settle(&pay, &wire, &[nf], vec![at(Inclusion::Included, 1)], &mut s).unwrap();
    assert!(out.archived_at.is_some() && !pay.exists(), "control: it names the record's block");
    // "Included" over a record that the payment's coin was spent without it: archived as superseded, never as included.
    let (_d, pay, mut s, wire, nf) = setup("219-included-over-superseded");
    scan_saw_lost(&mut s, &wire, [7; 32], &[nf], 1_447);
    let out = settle(&pay, &wire, &[nf], vec![at(Inclusion::Included, 7)], &mut s).unwrap();
    assert!(out.archived_at.is_some() && !pay.exists() && out.confirmation == Confirmation::Superseded, "{:?}", out.confirmation);
}

/// Story 21.9: a node that does not answer is given no word. The wallet's deep record is archived without it, the archive keeps no claim of that node, and
/// neither the line nor "Paid:" says it confirmed anything.
#[test]
fn story_21_9_a_silent_node_is_given_no_word() {
    use wallet::submit::settle_one;
    let (_d, pay, mut s, wire, nf) = setup("219-silent");
    scan_saw_payment(&mut s, &wire, 1, &[nf]);
    let out = settle_one(&pay, &Stub { down: true, ..Stub::default() }, &mut s).unwrap();
    assert_eq!(out.confirmation, Confirmation::Included);
    assert!(out.silent.is_some() && !pay.exists());
    let record: serde_json::Value = serde_json::from_str(&common::plain_record(&out.archived_at.as_ref().unwrap().with_extension("json"))).unwrap();
    assert_eq!(record["claims"].as_array().map(Vec::len), Some(0), "{record}");
    let line = wallet::words::settled(&out);
    assert!(line.contains("did not answer") && !line.contains("confirmed by"), "{line}");
    let paid = wallet::words::paid(out.scan.as_ref().unwrap(), &out.claims[0]);
    assert!(paid.contains("resting on this wallet's scan alone") && !paid.contains("confirmed by your node"), "{paid}");
}

/// What `status` says of the outbox beside `wallet_file`, as one text.
fn status_text(wallet_file: &std::path::Path, s: &mut Store, first: &dyn Transport, second: Option<&dyn Transport>) -> String {
    use wallet::status::{check_outbox, Node};
    let second = second.map(|transport| Node { name: "b:1", transport });
    let report = check_outbox(wallet_file, s, &Node { name: "a:1", transport: first }, second.as_ref()).unwrap();
    report.lines.into_iter().flat_map(|(_, l)| l).collect::<Vec<_>>().join("\n")
}

/// Story 21.9 (rewritten by Story 22.11: it was "a silent SECOND node leaves no Paid line"): a second node given to `status` is asked nothing, so it can be
/// neither silent nor a reason for a missing "Paid:". No "Paid:" is printed for the block the wallet's checked scan stops at (no depth seen), whatever the nodes
/// are; once the scan is past the block, "Paid:" says it rests on the wallet's scan and that no node was asked.
#[test]
fn story_21_9_an_unseen_depth_leaves_no_paid_line_and_a_second_node_is_never_the_reason() {
    use wallet::submit::NodeClaim;
    struct Pending;
    impl Transport for Pending {
        fn submit(&self, _: &[u8]) -> Result<(), TransportError> {
            Ok(())
        }
        fn is_included(&self, _: &[u8]) -> Result<bool, TransportError> {
            Ok(false)
        }
        fn inclusion_report(&self, _: &[u8]) -> Result<NodeClaim, TransportError> {
            Ok(NodeClaim { pending: true, ..NodeClaim::bare(Inclusion::NotYet) })
        }
    }
    let (d, _pay, mut s, wire, nf) = setup("219-silent-second");
    let kept = d.join("outbox").join("p.agcpay");
    std::fs::create_dir_all(d.join("outbox")).unwrap();
    std::fs::write(&kept, &wire).unwrap();
    let wallet_file = d.join("w.agcw");
    let decided = Stub { included: true, ..Stub::default() };
    let silent = Stub { down: true, ..Stub::default() };
    // No record: held, and "no record" is not left to be read as "not included". The second node, which is down, is never asked, so it is never said to be silent.
    let text = status_text(&wallet_file, &mut s, &decided, Some(&silent));
    assert!(text.contains("No record does not mean it was not included") && !text.contains("Paid:") && !text.contains("did not answer"), "{text}");
    // The wallet stands AT the payment's block: it has seen no depth.
    scan_tree_block(&mut s, &wire, 1, [1; 32], 0, &outputs_of(&wire), &[nf]);
    s.mark_tree_verified().unwrap();
    let text = status_text(&wallet_file, &mut s, &Pending, None);
    assert!(text.contains("this payment is in block 1") && !text.contains("Paid:"), "{text}");
    checked_to(&mut s, 3);
    let text = status_text(&wallet_file, &mut s, &Pending, None);
    assert!(text.contains("Paid: in block 1") && text.contains("resting on this wallet's scan alone: no node was asked"), "control: {text}");
    // The same payment with a second node given: the same lines, and the second node, which is down, is not what they are about.
    let text = status_text(&wallet_file, &mut s, &Pending, Some(&silent));
    // Story 22.11: the second node is never asked, so the payment's line is the one with no second node (NotYet: "`status` does not scan: run ..."), not the
    // held line's "..., so run ..." this test was written against (owed run, 2026-12-10).
    assert!(text.contains("Paid: in block 1") && !text.contains("did not answer") && text.contains("`status` does not scan: run `agc-wallet scan"), "{text}");
    // Deep enough by the wallet's own scan: archived, with no node asked and the second node not consulted.
    checked_to(&mut s, 1_441);
    let text = status_text(&wallet_file, &mut s, &decided, Some(&silent));
    assert!(!text.contains("did not answer") && text.contains("No node was asked.") && !kept.exists(), "{text}");
}

/// Story 21.9 (DW-1369), kept by Story 22.11: the second node is not sent a payment, whatever the first says of it or the scan has recorded. It is never asked
/// anything (`story_22_11_the_second_node_is_never_asked_a_height_a_payment_chose`); a payment the scan decided is archived with no node asked.
#[test]
fn story_21_9_the_second_node_is_not_sent_a_payment_the_first_does_not_know() {
    use wallet::status::{check_outbox, Node};
    struct Counts(std::cell::Cell<u32>);
    impl Transport for Counts {
        fn submit(&self, _: &[u8]) -> Result<(), TransportError> {
            self.0.set(self.0.get() + 1);
            Ok(())
        }
        fn is_included(&self, _: &[u8]) -> Result<bool, TransportError> {
            self.0.set(self.0.get() + 1);
            Ok(false)
        }
    }
    let (d, _pay, mut s, wire, nf) = setup("219-second-not-asked");
    scan_saw_payment(&mut s, &wire, 1, &[nf]);
    std::fs::create_dir_all(d.join("outbox")).unwrap();
    let kept = d.join("outbox").join("p.agcpay");
    std::fs::write(&kept, &wire).unwrap();
    let (first, second) = (Counts(std::cell::Cell::new(0)), Counts(std::cell::Cell::new(0)));
    let report = check_outbox(&d.join("w.agcw"), &mut s, &Node { name: "a:1", transport: &first }, Some(&Node { name: "b:1", transport: &second })).unwrap();
    assert_eq!((first.0.get(), second.0.get()), (0, 0), "the scan decided it: no node was sent the payment");
    assert!(report.archived == 1 && !kept.exists());
}

// ---------------------------------------------------------------------------------------------------------------------------------------------------------
// Story 21.17 (D-835): killing tests for survivors of the mutation run of `submit.rs` (`wallet/scripts/wallet_mutants.py`). Each names the mutant it kills.

mod story_21_17 {
    use std::path::{Path, PathBuf};
    use wallet::grpc::SpentBy;
    use wallet::inclusion::{Fact, PaymentRecord};
    use wallet::store::ROLLBACK_CAP;
    use wallet::submit::{archive_dir_of, settle_one, Confirmation, EvidenceState, Inclusion, NodeClaim, Scanned, Transport, TransportError};

    fn record(fact: Fact) -> PaymentRecord {
        PaymentRecord { fact, height: 10, block_hash: [7; 32], served_by: String::new(), checked: true }
    }
    fn included() -> Fact {
        Fact::Included { first_leaf: 0 }
    }
    fn scanned(fact: Fact, tip: u64, needed: u64) -> Scanned {
        Scanned { record: record(fact), tip, unchecked_to: None, needed_depth: needed }
    }
    /// A claim that agrees with an "included" record at block 10 in every respect.
    fn agreeing() -> NodeClaim {
        NodeClaim { height: Some(10), block_hash: Some([7; 32]), ..NodeClaim::bare(Inclusion::Included) }
    }

    /// A transport that answers every question with one claim.
    struct Says(NodeClaim);
    impl Transport for Says {
        fn submit(&self, _: &[u8]) -> Result<(), TransportError> {
            Ok(())
        }
        fn is_included(&self, _: &[u8]) -> Result<bool, TransportError> {
            Ok(true)
        }
        fn inclusion_report(&self, _: &[u8]) -> Result<NodeClaim, TransportError> {
            Ok(self.0.clone())
        }
    }

    /// Kills `replace match guard !self.test_depth() with true in NodeClaim::depth`: only a claim NOT under a test depth is counted to the lower of the two tips.
    #[test]
    fn story_21_17_a_depth_is_counted_to_the_lower_tip_unless_a_test_depth_was_set() {
        let real = NodeClaim { height: Some(10), tip_height: Some(100), scanned_tip: Some(50), ..NodeClaim::bare(Inclusion::Included) };
        assert_eq!(real.depth(), Some(40), "the wallet's own, lower tip");
        let test = NodeClaim { needed_depth: Some(1), ..real.clone() };
        assert!(test.test_depth());
        assert_eq!(test.depth(), Some(90), "a test depth is counted to the node's tip");
        // The other direction: a node tip below the wallet's is the lower one.
        let behind = NodeClaim { tip_height: Some(30), ..real };
        assert_eq!(behind.depth(), Some(20));
    }

    /// Kills `replace NodeClaim::deep_enough -> bool with true`: a claim whose block is not yet deep enough by the wallet's own tip leaves the payment `NotYet`; a deep
    /// one (control) is held for lack of a record.
    #[test]
    fn story_21_17_a_claim_that_is_not_deep_enough_waits_and_a_deep_one_is_held_for_want_of_a_record() {
        let (_d, pay, mut s, _wire, _nf) = super::setup("s21-17-deep");
        let shallow = NodeClaim { height: Some(10), tip_height: Some(11), ..NodeClaim::bare(Inclusion::Included) };
        let out = settle_one(&pay, &Says(shallow), &mut s).unwrap();
        assert_eq!(out.confirmation, Confirmation::NotYet, "the wallet has scanned nothing past block 10");
        s.set_last_scanned_height(10 + ROLLBACK_CAP + 5).unwrap();
        let deep = NodeClaim { height: Some(10), tip_height: Some(10 + ROLLBACK_CAP + 5), ..NodeClaim::bare(Inclusion::Included) };
        let out = settle_one(&pay, &Says(deep), &mut s).unwrap();
        assert!(matches!(out.confirmation, Confirmation::Held(_)), "{:?}", out.confirmation);
        assert!(pay.exists() && out.archived_at.is_none(), "no record: nothing is archived");
    }

    /// Kills `replace < with <= in on_my_tip`: when the wallet's last checked block IS the block it scanned to, there is no unchecked block above it.
    #[test]
    fn story_21_17_a_scan_checked_to_its_own_end_has_no_unchecked_blocks() {
        let (_d, pay, mut s, wire, nf) = super::setup("s21-17-ontip");
        super::scan_tree_block(&mut s, &wire, 1, [1; 32], 0, &super::outputs_of(&wire), &[nf]);
        super::checked_to(&mut s, 50);
        let claim = NodeClaim { height: Some(10), tip_height: Some(50), ..NodeClaim::bare(Inclusion::Included) };
        let out = settle_one(&pay, &Says(claim), &mut s).unwrap();
        assert_eq!((out.claims[0].scanned_tip, out.claims[0].unchecked_to), (Some(50), None));
    }

    /// Kills `replace Scanned::test_depth -> bool with false` and `replace < with > in Scanned::test_depth`, and pins `depth_seen` beside it.
    #[test]
    fn story_21_17_a_needed_depth_below_the_rollback_cap_is_a_test_depth() {
        assert!(scanned(included(), 10, 1).test_depth());
        assert!(!scanned(included(), 10, ROLLBACK_CAP).test_depth());
        assert!(!scanned(included(), 10, ROLLBACK_CAP + 1).test_depth());
        // A wallet that has not scanned past the block has seen no depth, unless a test depth was set.
        assert!(!scanned(included(), 10, ROLLBACK_CAP).depth_seen());
        assert!(scanned(included(), 10, 1).depth_seen());
        assert!(scanned(included(), 11, ROLLBACK_CAP).depth_seen());
    }

    /// Kills `replace && with || in Scanned::agreed_by` (both): every condition must hold, each one failing alone makes the claim no agreement.
    #[test]
    fn story_21_17_a_claim_agrees_with_a_record_only_when_every_condition_holds() {
        let rec = scanned(included(), 3_000, ROLLBACK_CAP);
        assert!(rec.agreed_by(&agreeing()), "control: the claim says what the record says");
        assert!(!rec.agreed_by(&NodeClaim { spent_by: SpentBy::Other, ..agreeing() }), "a different payment spent the coin");
        assert!(!rec.agreed_by(&NodeClaim { spent_by: SpentBy::NotAsked, ..agreeing() }), "no attribution at all");
        assert!(!rec.agreed_by(&NodeClaim { inclusion: Inclusion::Superseded, ..agreeing() }), "the other fate, said of this payment");
        assert!(!rec.agreed_by(&NodeClaim { height: Some(11), ..agreeing() }), "another block");
        assert!(!rec.agreed_by(&NodeClaim { height: None, ..agreeing() }), "no block");
        assert!(!rec.agreed_by(&NodeClaim { block_hash: Some([8; 32]), ..agreeing() }), "another hash");
        assert!(!rec.agreed_by(&NodeClaim { evidence: EvidenceState::Missing, ..agreeing() }));
        assert!(!rec.agreed_by(&NodeClaim { evidence: EvidenceState::Failed("no".into()), ..agreeing() }));
        assert!(rec.agreed_by(&NodeClaim { block_hash: None, ..agreeing() }), "a claim that names no hash is not at odds with the record's");
    }

    /// Kills `replace || with && in Scanned::contradicted_by` (both: the other fate of an included record, and of a superseded one).
    #[test]
    fn story_21_17_either_half_of_the_other_fate_contradicts_the_record() {
        let inc = scanned(included(), 3_000, ROLLBACK_CAP);
        let lost = scanned(Fact::Superseded, 3_000, ROLLBACK_CAP);
        let quiet = NodeClaim { height: None, block_hash: None, ..NodeClaim::bare(Inclusion::NotYet) };
        assert!(!inc.contradicted_by(&quiet) && !lost.contradicted_by(&quiet), "control: a claim that says nothing contradicts nothing");
        // An included record: the node says "superseded", or says another payment spent the coin, either alone.
        assert!(inc.contradicted_by(&NodeClaim { inclusion: Inclusion::Superseded, spent_by: SpentBy::This, ..quiet.clone() }));
        assert!(inc.contradicted_by(&NodeClaim { spent_by: SpentBy::Other, ..quiet.clone() }));
        // A superseded record: the node says "included", or that this payment spent the coin in a block, either alone.
        assert!(lost.contradicted_by(&NodeClaim { inclusion: Inclusion::Included, spent_by: SpentBy::NotAsked, ..quiet.clone() }));
        assert!(lost.contradicted_by(&NodeClaim { spent_by: SpentBy::This, height: Some(10), ..quiet.clone() }));
        assert!(!lost.contradicted_by(&NodeClaim { spent_by: SpentBy::This, height: None, ..quiet.clone() }), "this payment spent it, in no named block: not yet a claim");
        // The rest of the clause: another block, another hash, evidence that is missing or fails.
        assert!(inc.contradicted_by(&NodeClaim { height: Some(11), ..quiet.clone() }));
        assert!(inc.contradicted_by(&NodeClaim { block_hash: Some([8; 32]), ..quiet.clone() }));
        assert!(inc.contradicted_by(&NodeClaim { evidence: EvidenceState::Missing, ..quiet.clone() }));
        assert!(inc.contradicted_by(&NodeClaim { evidence: EvidenceState::Failed("x".into()), ..quiet }));
    }

    /// Kills `replace match guard !d.as_os_str().is_empty() with true in archive_dir_of`: a bare file name has the empty path as its parent, and its archive is `./archive`.
    #[test]
    fn story_21_17_the_archive_of_a_bare_file_name_is_beside_the_working_directory() {
        assert_eq!(archive_dir_of(Path::new("pay.bin")), PathBuf::from("./archive"));
        assert_eq!(archive_dir_of(Path::new("outbox/pay.bin")), PathBuf::from("./archive"));
        assert_eq!(archive_dir_of(Path::new("/w/outbox/pay.bin")), PathBuf::from("/w/archive"));
        assert_eq!(archive_dir_of(Path::new("/w/elsewhere/pay.bin")), PathBuf::from("/w/elsewhere/archive"));
    }

    /// Kills `replace match guard n == WIRE_LEN_822 with false in read_payment` and the two `replace + with` of its offset: a two-input payment file is a payment,
    /// is offered to the node byte for byte, and its two nullifiers are read at their own offsets.
    #[test]
    fn story_21_17_a_two_input_payment_file_is_offered_and_read() {
        let (d, _pay, _s, _wire, _nf) = super::setup("s21-17-822");
        let mut wire = vec![0x33u8; wallet::pair_pay::WIRE_LEN_TWO];
        wire[wallet::pair_pay::OFF2_NULLIFIER_A..][..32].copy_from_slice(&[0xA1; 32]);
        wire[wallet::pair_pay::OFF2_NULLIFIER_B..][..32].copy_from_slice(&[0xB2; 32]);
        let path = d.join("two.bin");
        std::fs::write(&path, &wire).unwrap();
        let stub = super::Stub::default();
        wallet::submit::submit(&path, &stub, None).expect("an 822-byte payment is a payment");
        assert_eq!(stub.got.borrow().as_slice(), [wire.clone()]);
        // Its nullifiers are the two at their offsets: a scan that saw the second spent makes the wallet say so (no record: a held line that names the spend).
        let mut s = super::setup("s21-17-822b").2;
        super::scan_saw_spend(&mut s, 5, &[[0xB2; 32]]);
        let claim = NodeClaim { height: Some(5), tip_height: Some(9), ..NodeClaim::bare(Inclusion::Included) };
        let out = settle_one(&path, &Says(claim), &mut s).unwrap();
        assert_eq!(out.scan, None, "no record of the payment itself");
        assert!(out.note.as_deref().is_some_and(|n| n.contains('5')), "the spend seen at block 5 is named: {:?}", out.note);
    }

    /// Kills `replace reason_of -> String with String::new()` and `with "xyzzy".into()`: a first node that does not answer is named with ITS reason, over a
    /// record that archives the payment without it. (Story 22.11: it was a second node's reason; no second node is asked.)
    #[test]
    fn story_21_17_a_silent_node_is_given_its_own_reason() {
        let (_d, pay, mut s, wire, nf) = super::setup("s21-17-reason");
        super::scan_saw_payment(&mut s, &wire, 1, &[nf]);
        let first = super::Stub { down: true, ..Default::default() };
        let out = settle_one(&pay, &first, &mut s).unwrap();
        assert_eq!(out.silent.as_deref(), Some("connection refused"));
    }

    /// Story 22.11 (rewritten from "a pending payment is asked of the second node", which killed the mutants of `settle_two`): the first node holds the payment
    /// pending; one claim is kept and a second node given to `status` is asked nothing.
    #[test]
    fn story_21_17_a_pending_payment_is_not_asked_of_the_second_node() {
        use wallet::status::{check_outbox, Node};
        let (d, _pay, mut s, wire, _nf) = super::setup("s21-17-pending");
        std::fs::create_dir_all(d.join("outbox")).unwrap();
        std::fs::write(d.join("outbox").join("p.agcpay"), &wire).unwrap();
        let pending = || NodeClaim { pending: true, ..NodeClaim::bare(Inclusion::NotYet) };
        let second = super::Stub { down: true, ..Default::default() };
        let report = check_outbox(&d.join("w.agcw"), &mut s, &Node { name: "a:1", transport: &Says(pending()) }, Some(&Node { name: "b:1", transport: &second })).unwrap();
        assert!(second.got.borrow().is_empty());
        let lines = report.lines[0].1.join("\n");
        assert!(!lines.contains("b:1") && !lines.contains("did not answer"), "{lines}");
        assert!(report.second_node.as_deref().is_some_and(|l| l.contains("b:1") && l.contains("was not asked about any payment")));
        let out = settle_one(&d.join("outbox").join("p.agcpay"), &Says(pending()), &mut s).unwrap();
        assert_eq!((out.confirmation, out.claims.len()), (Confirmation::NotYet, 1));
    }

    /// Story 22.11 (rewritten from "two nodes that name another block or hash disagree", which killed the mutants of `held_reason`): a node that names another
    /// block, or another hash, than the wallet's record holds nothing: the record decides and the payment is archived.
    #[test]
    fn story_21_17_a_node_that_names_another_block_or_hash_does_not_hold_the_archive() {
        let archived = |claim: NodeClaim, name: &str| {
            let (_d, pay, mut s, wire, nf) = super::setup(name);
            super::scan_saw_payment(&mut s, &wire, 1, &[nf]);
            let out = wallet::submit::settle(&pay, &wire, &[nf], vec![claim], &mut s).unwrap();
            out.archived_at.is_some() && !pay.exists()
        };
        let inc = |h: u64, hash: u8| NodeClaim { height: Some(h), tip_height: Some(5_000), block_hash: Some([hash; 32]), ..NodeClaim::bare(Inclusion::Included) };
        assert!(archived(inc(10, 1), "s21-17-held-a"), "another block");
        assert!(archived(inc(1, 2), "s21-17-held-b"), "the record's block under another hash");
        assert!(archived(inc(1, 1), "s21-17-held-c"), "control: the record's block");
    }

    /// Story 22.11 (rewritten from "a first node that is undecided is not a disagreement", which killed `replace match guard first.inclusion != NotYet with
    /// true in settle_asked`): over a deep record a node that does not say the payment is decided holds nothing either: the record archives it.
    #[test]
    fn story_21_17_a_first_node_that_is_undecided_does_not_hold_a_recorded_payment() {
        let (_d, pay, mut s, wire, nf) = super::setup("s21-17-undecided");
        super::scan_saw_payment(&mut s, &wire, 1, &[nf]);
        let out = wallet::submit::settle(&pay, &wire, &[nf], vec![NodeClaim::bare(Inclusion::NotYet)], &mut s).unwrap();
        assert_eq!(out.confirmation, Confirmation::Included);
        assert!(!pay.exists() && out.archived_at.is_some());
    }

    /// Story 22.11 (rewritten from "one node at odds with the record holds the archive", which killed `replace || with && in settle_asked`): a node that says
    /// another payment spent the coin does NOT hold the archive of a deep record; the line says what it said that the record does not.
    #[test]
    fn story_21_17_a_node_at_odds_with_the_record_does_not_hold_the_archive_and_is_said() {
        let (_d, pay, mut s, wire, nf) = super::setup("s21-17-either");
        super::scan_saw_payment(&mut s, &wire, 1, &[nf]);
        let right = NodeClaim { height: Some(1), ..NodeClaim::bare(Inclusion::Included) };
        let odd = NodeClaim { spent_by: SpentBy::Other, ..right.clone() };
        let out = wallet::submit::settle(&pay, &wire, &[nf], vec![odd], &mut s).unwrap();
        assert!(out.archived_at.is_some() && !pay.exists(), "{:?}", out.confirmation);
        assert!(wallet::words::settled(&out).contains("says a different payment of this coin was mined"));
    }

    /// Story 22.11 (rewritten from "two answers about a decided payment are said at once even before the record is deep", which killed the five mutants of
    /// `claims.len() > 1 && first.inclusion != NotYet`): over a record NOT yet deep enough one node, decided or not, only waits.
    #[test]
    fn story_21_17_one_answer_about_a_decided_payment_only_waits_before_the_record_is_deep() {
        let shallow = |name: &str| {
            let (_d, pay, mut s, wire, nf) = super::setup(name);
            super::scan_tree_block(&mut s, &wire, 1, [1; 32], 0, &super::outputs_of(&wire), &[nf]);
            super::checked_to(&mut s, 50);
            (pay, s, wire, nf, _d)
        };
        let at = |i: Inclusion, h: u64| NodeClaim { height: Some(h), ..NodeClaim::bare(i) };
        let (pay, mut s, wire, nf, _d) = shallow("s21-17-shallow-a");
        let out = wallet::submit::settle(&pay, &wire, &[nf], vec![at(Inclusion::Included, 2)], &mut s).unwrap();
        assert_eq!(out.confirmation, Confirmation::NotYet, "a node that names another block does not hold or hurry it");
        let (pay, mut s, wire, nf, _d) = shallow("s21-17-shallow-b");
        let out = wallet::submit::settle(&pay, &wire, &[nf], vec![NodeClaim::bare(Inclusion::NotYet)], &mut s).unwrap();
        assert_eq!(out.confirmation, Confirmation::NotYet, "an undecided node only waits");
        let (pay, mut s, wire, nf, _d) = shallow("s21-17-shallow-c");
        let out = wallet::submit::settle(&pay, &wire, &[nf], vec![at(Inclusion::Included, 1)], &mut s).unwrap();
        assert_eq!(out.confirmation, Confirmation::NotYet, "one node, not deep: waits");
    }

    /// Kills the three mutants of the guard in `without_record` (`with true`, `with false`, `&& with ||`): the note that says what the scan does not know is left out
    /// ONLY of the one held sentence that already says it (no record at all, no unchecked record); every other held line carries it.
    #[test]
    fn story_21_17_the_no_record_note_is_left_out_only_of_the_sentence_that_says_it_already() {
        let (_d, pay, mut s, wire, nf) = super::setup("s21-17-note");
        s.set_last_scanned_height(5_000).unwrap();
        let said = NodeClaim { height: Some(10), tip_height: Some(5_000), block_hash: Some([1; 32]), ..NodeClaim::bare(Inclusion::Included) };
        let out = wallet::submit::settle(&pay, &wire, &[nf], vec![said.clone()], &mut s).unwrap();
        let Confirmation::Held(why) = &out.confirmation else { panic!("{:?}", out.confirmation) };
        assert!(why.contains(wallet::words::NO_RECORD_LEAD), "{why}");
        assert_eq!(out.note, None, "the sentence says it all");
        // A Held line that does not say it (Story 22.11: it was the two nodes' "disagree"): the node says it is not synced, so nothing is decided on its word.
        let behind = NodeClaim { sync: wallet::node_sync::NodeSync::from_wire(Some(false), 0), ..said };
        let out = wallet::submit::settle(&pay, &wire, &[nf], vec![behind], &mut s).unwrap();
        let Confirmation::Held(why) = &out.confirmation else { panic!("{:?}", out.confirmation) };
        assert!(!why.contains(wallet::words::NO_RECORD_LEAD), "{why}");
        assert!(out.note.as_deref().is_some_and(|n| n.contains("has scanned block 10")), "{:?}", out.note);
    }
}

// ---- Story 21.20 (D-835, T15): a node says when it is not the chain, and the wallet believes it --------------------------------------------------------

mod story_21_20 {
    use super::*;
    use prost::Message;
    use wallet::grpc::GrpcTransport;
    use wallet::node_sync::{NodeSync, SyncVerdict, STALE_TIP_SECS};
    use wallet::route::{offer, Offered};
    use wallet::submit::{settle, NodeClaim};

    /// What a node says of a payment, as bytes: the status reply with the two ADDITIVE fields (16, 17), and the submit reply (1, 2).
    #[derive(Clone, PartialEq, prost::Message)]
    struct StatusReply {
        #[prost(int32, tag = "1")]
        state: i32,
        #[prost(uint64, tag = "2")]
        included_height: u64,
        #[prost(uint64, tag = "3")]
        tip_height: u64,
        #[prost(int32, tag = "14")]
        pending_is: i32,
        #[prost(bool, optional, tag = "16")]
        synced: Option<bool>,
        #[prost(uint64, tag = "17")]
        tip_age_secs: u64,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    struct SubmitReply {
        #[prost(bool, optional, tag = "1")]
        synced: Option<bool>,
        #[prost(uint64, tag = "2")]
        tip_age_secs: u64,
    }

    /// A node that answers status with `status` and accepts a submit, both saying `says` of its own sync (`None`: an older node that sends neither).
    fn node(state: i32, pending_is: i32, says: Option<(bool, u64)>) -> GrpcTransport {
        GrpcTransport::scripted(Box::new(move |path, _| {
            let (synced, tip_age_secs) = says.map_or((None, 0), |(s, a)| (Some(s), a));
            Ok(if path.ends_with("GetAgcPaymentStatus") {
                StatusReply { state, included_height: 0, tip_height: 9, pending_is, synced, tip_age_secs }.encode_to_vec()
            } else {
                SubmitReply { synced, tip_age_secs }.encode_to_vec()
            })
        }))
    }

    fn behind() -> NodeSync {
        NodeSync::from_wire(Some(false), 2 * 86_400)
    }

    #[test]
    fn story_21_20_the_two_fields_read_as_current_not_synced_stale_or_unknown() {
        assert_eq!(NodeSync::from_wire(Some(true), 10).verdict(), SyncVerdict::Current);
        assert_eq!(NodeSync::from_wire(Some(true), STALE_TIP_SECS).verdict(), SyncVerdict::Current, "the bound itself is current");
        assert_eq!(NodeSync::from_wire(Some(true), STALE_TIP_SECS + 1).verdict(), SyncVerdict::Stale);
        assert_eq!(NodeSync::from_wire(Some(true), u64::MAX).verdict(), SyncVerdict::Stale, "a node that could not read its tip's time is not current");
        assert_eq!(NodeSync::from_wire(Some(false), 0).verdict(), SyncVerdict::NotSynced, "not synced is not synced, however young the tip");
        assert_eq!(NodeSync::from_wire(None, 0).verdict(), SyncVerdict::Unknown, "neither field: unknown, never synced");
        assert_eq!(NodeSync::from_wire(None, 5).verdict(), SyncVerdict::Unknown, "an age without the flag is not a word of a node that knows");
        assert!(NodeSync::from_wire(Some(true), 10).decisive() && NodeSync::UNKNOWN.decisive());
        assert!(!NodeSync::from_wire(Some(false), 0).decisive() && !NodeSync::from_wire(Some(true), 601).decisive());
        assert_eq!(NodeSync::from_wire(Some(false), u64::MAX).tip_age(), None);
        assert_eq!(NodeSync::from_wire(Some(false), 77).tip_age(), Some(77));
    }

    #[test]
    fn story_21_20_the_transport_reads_both_fields_and_an_old_reply_reads_as_unknown() {
        let (_d, _pay, _s, wire, _) = setup("2120-read");
        let says = |says| node(0, 0, says);
        let status = says(Some((false, 7_200))).status(&wire).unwrap();
        assert_eq!(status.sync, NodeSync::from_wire(Some(false), 7_200));
        assert_eq!(says(Some((true, 12))).status(&wire).unwrap().sync, NodeSync::from_wire(Some(true), 12));
        assert_eq!(says(None).status(&wire).unwrap().sync, NodeSync::UNKNOWN, "an old node's reply carries neither field");
        // The submit reply carries them too, and the transport keeps the last it read, whatever the route.
        let t = says(Some((false, 99)));
        assert_eq!(t.node_sync(), NodeSync::UNKNOWN, "before any reply: unknown");
        t.submit(&wire).unwrap();
        assert_eq!(t.node_sync(), NodeSync::from_wire(Some(false), 99));
    }

    /// The claim a node's status makes carries the node's own word, so the words and the decision can read it.
    #[test]
    fn story_21_20_a_claim_carries_the_nodes_sync_state() {
        let (_d, _pay, _s, wire, _) = setup("2120-claim");
        let claim = |says| wallet::submit::Transport::inclusion_report(&node(0, 0, says), &wire).unwrap();
        assert_eq!(claim(Some((false, 5))).sync, NodeSync::from_wire(Some(false), 5));
        assert!(!claim(Some((false, 5))).decisive() && claim(Some((true, 5))).decisive() && claim(None).decisive());
    }

    /// The decisive one: the wallet's scan saw a block that spends the coin and holds neither output, deep enough. A node that is current lets it be
    /// archived as lost; a node that says it is not synced does not, and the payment stays.
    #[test]
    fn story_21_20_a_payment_is_not_called_lost_on_a_node_that_is_not_synced() {
        let lost_for = |name: &str, sync: NodeSync| {
            let (d, pay, mut s, wire, nf) = setup(name);
            scan_saw_lost(&mut s, &wire, [7; 32], &[nf], 2_000);
            let claim = NodeClaim { node: "a:1".into(), sync, ..NodeClaim::bare(Inclusion::NotYet) };
            let out = settle(&pay, &wire, &[nf], vec![claim], &mut s).unwrap();
            let archived = wallet::archive::list(&d.join("archive"), None).unwrap().len();
            (out, pay.exists(), archived)
        };
        let (honest, kept, archived) = lost_for("2120-honest", NodeSync::from_wire(Some(true), 20));
        assert_eq!((honest.confirmation, kept, archived), (Confirmation::Superseded, false, 1), "control: a current node, the record decides as before");
        let (old, kept, archived) = lost_for("2120-old", NodeSync::UNKNOWN);
        assert_eq!((old.confirmation, kept, archived), (Confirmation::Superseded, false, 1), "an older node that sends neither field decides as it always did");
        for (name, sync) in [("2120-behind", behind()), ("2120-restarted", NodeSync::from_wire(Some(false), u64::MAX)), ("2120-stale", NodeSync::from_wire(Some(true), 4_000))] {
            let (out, kept, archived) = lost_for(name, sync);
            assert!(matches!(&out.confirmation, Confirmation::Held(why) if why.contains("Nothing was archived, released or called lost")), "{name}: {:?}", out.confirmation);
            assert!(kept && archived == 0 && out.archived_at.is_none(), "{name}: the payment stays in the outbox, nothing is archived");
            let said = wallet::words::settled(&out);
            assert!(said.contains("not synced") || said.contains("more than"), "{name}: the line says the node is not the chain: {said}");
            assert!(said.contains("a:1"), "{name}: and names the node: {said}");
        }
    }

    /// An included record is the wallet's own, and a node that is behind did not make it: it is archived as before, and what the node said of its own state is
    /// said beside the line.
    #[test]
    fn story_21_20_the_sentence_names_the_node_and_its_tip_age() {
        let said = wallet::words::node_state("a:1", &behind()).expect("a node that is not synced is said so");
        assert!(said.contains("Your node (a:1) says it is not synced") && said.contains("2 days old"), "{said}");
        assert!(said.contains("decides nothing on its word"), "{said}");
        let stale = wallet::words::node_state("a:1", &NodeSync::from_wire(Some(true), 4_000)).expect("stale");
        assert!(stale.contains("synced, but its newest block is 66 min old") && stale.contains("10 min"), "{stale}");
        let unreadable = wallet::words::node_state("a:1", &NodeSync::from_wire(Some(false), u64::MAX)).unwrap();
        assert!(unreadable.contains("could not say how old"), "{unreadable}");
        assert_eq!(wallet::words::node_state("a:1", &NodeSync::from_wire(Some(true), 3)), None, "a current node needs no sentence");
        assert_eq!(wallet::words::node_state("a:1", &NodeSync::UNKNOWN), None);
        assert!(wallet::words::node_sync_unsaid("a:1").contains("did not say whether it is synced"));
    }

    /// The offer path: a node that is not synced and says it holds the payment, or that a block does, does not settle the offer; one that says nothing is
    /// known of the payment is still offered the bytes. A current node behaves as before.
    #[test]
    fn story_21_20_an_unsynced_node_does_not_settle_an_offer_but_still_takes_the_bytes() {
        let (_d, _pay, _s, wire, _) = setup("2120-offer");
        let behind = Some((false, 2 * 86_400));
        // pending_is 1 = "the pool holds this payment".
        assert_eq!(offer(&wire, &node(1, 1, Some((true, 5)))).unwrap(), Offered::AlreadyPending, "control: a current node");
        assert_eq!(offer(&wire, &node(1, 1, None)).unwrap(), Offered::AlreadyPending, "an older node decides as it did");
        let o = offer(&wire, &node(1, 1, behind)).unwrap();
        assert_eq!(o, Offered::PendingUnattributed);
        assert!(!o.settles(), "a node that is behind does not settle the offer");
        assert_eq!(offer(&wire, &node(0, 0, behind)).unwrap(), Offered::Accepted, "it knows nothing of the payment: the bytes are offered and taken");
    }
}
