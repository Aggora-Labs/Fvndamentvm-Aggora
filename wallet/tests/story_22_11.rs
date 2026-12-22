//! Story 22.11 (D-836, finding L14): `status` names a payment to a node only when the wallet's own scan cannot decide it, one payment a run, and never to a second
//! node. Every test names, in its comment, the wrong behaviour it would let through. `[CANDIDATE]`; nothing clears I-9.
//! Run: `cd wallet && cargo test --release --locked --features test-esk story_22_11_ -- --test-threads=1`.
use rand::rngs::StdRng;
use rand::SeedableRng;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use wallet::inclusion::PaymentWatch;
use wallet::keys::Address;
use wallet::status::{check_outbox_with, Node, StatusReport, NOT_ASKED_IN_THIS_RUN, NO_NODE_WAS_ASKED, STATUS_ASKS_PER_RUN};
use wallet::store::{Kdf, Spend, Store, TreeBlock, ROLLBACK_CAP};
use wallet::submit::{Confirmation, Inclusion, NodeClaim, Transport, TransportError};

// ---- fixtures -----------------------------------------------------------------------------------------------------------------------------------------

/// A transport that logs every question it is asked with the payment's nullifier, and answers "not decided" (or "pending").
#[derive(Default)]
struct Recording {
    log: RefCell<Vec<(&'static str, [u8; 32])>>,
    pending: bool,
}

fn nullifier_of(wire: &[u8]) -> [u8; 32] {
    wire[32..64].try_into().unwrap()
}

impl Transport for Recording {
    fn submit(&self, wire: &[u8]) -> Result<(), TransportError> {
        self.log.borrow_mut().push(("submit", nullifier_of(wire)));
        Ok(())
    }
    fn is_included(&self, wire: &[u8]) -> Result<bool, TransportError> {
        self.log.borrow_mut().push(("is_included", nullifier_of(wire)));
        Ok(false)
    }
    fn inclusion_report(&self, wire: &[u8]) -> Result<NodeClaim, TransportError> {
        self.log.borrow_mut().push(("inclusion_report", nullifier_of(wire)));
        Ok(NodeClaim { pending: self.pending, ..NodeClaim::bare(Inclusion::NotYet) })
    }
}

impl Recording {
    fn calls(&self) -> usize {
        self.log.borrow().len()
    }
    fn nullifiers(&self) -> std::collections::BTreeSet<[u8; 32]> {
        self.log.borrow().iter().map(|(_, n)| *n).collect()
    }
}

struct Rig {
    dir: PathBuf,
    wallet_file: PathBuf,
    store: Store,
    wires: Vec<Vec<u8>>,
    files: Vec<PathBuf>,
}

/// A wallet and `n` payments in its outbox (synthetic bytes laid out `root | nullifier | outputs | ...`, as `tests/submit.rs` does), none recorded by any scan.
fn rig(name: &str, n: usize) -> Rig {
    let dir = std::env::temp_dir().join(format!("agc-story-22-11-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("outbox")).unwrap();
    let wallet_file = dir.join("w.agcw");
    let addr = Address { pk: [1u8; 32], pk_d: [2u8; 32] };
    let store = Store::create(&wallet_file, "pw", Kdf::TESTING, &[7u8; 16], agc_constants::Network::MainNet, &addr, true).unwrap();
    let mut wires = Vec::new();
    let mut files = Vec::new();
    for k in 0..n as u8 {
        let mut wire = vec![9u8; wallet::send::wire_size()];
        wire[0..32].copy_from_slice(&[0xA0 + k; 32]);
        wire[32..64].copy_from_slice(&[0x50 + k; 32]);
        wire[64..96].copy_from_slice(&[0x20 + k; 32]);
        // Each output a canonical BN254 element (below 0x3064...): the scan's tree hashes them. `0x30 + k` was above the modulus from k = 1 (owed run, 2026-12-10).
        wire[96..128].copy_from_slice(&[0x28 + k; 32]);
        let file = wallet::route::outbox_file(&dir.join("outbox"), &wire);
        std::fs::write(&file, &wire).unwrap();
        wires.push(wire);
        files.push(file);
    }
    Rig { dir, wallet_file, store, wires, files }
}

impl Rig {
    fn run(&mut self, first: &dyn Transport, second: Option<&Recording>, rng: &mut StdRng) -> StatusReport {
        let second = second.map(|transport| Node { name: "b:1", transport: transport as &dyn Transport });
        check_outbox_with(&self.wallet_file, &mut self.store, &Node { name: "a:1", transport: first }, second.as_ref(), rng).unwrap()
    }
    fn archived(&self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(self.dir.join("archive"))
            .map(|r| r.map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "agcpay")).collect())
            .unwrap_or_default();
        v.sort();
        v
    }
    /// The wallet's own scan records payment `k` in block `height`: its two outputs side by side (`lost == false`) or its nullifier listed without them.
    fn scan_records(&mut self, k: usize, height: u64, lost: bool) {
        let wire = self.wires[k].clone();
        let nf = nullifier_of(&wire);
        let leaves: [[u8; 32]; 2] = if lost { [[0x0C; 32], [0x0D; 32]] } else { [wire[64..96].try_into().unwrap(), wire[96..128].try_into().unwrap()] };
        let mut h = wallet::hash::Hasher::new().unwrap();
        let mut watch = PaymentWatch::default();
        assert!(watch.add(&wire, Path::new("pay.bin")));
        for below in self.store.last_scanned_height() + 1..height {
            let tree = TreeBlock { hasher: &mut h, first_index: 0, leaves: &[], genesis_leaf: None };
            self.store.apply_scanned_block_spending(below, &[below as u8; 32], &[], Some(tree), &[]).unwrap();
        }
        let matches = watch.match_block(0, &leaves, &[nf]);
        let spend = Spend { commitment: nf.map(|b| !b), nullifier: nf };
        let tree = TreeBlock { hasher: &mut h, first_index: 0, leaves: &leaves, genesis_leaf: None };
        self.store.apply_scanned_block_matching(height, &[height as u8; 32], &[], Some(tree), &[spend], &matches, "").unwrap();
    }
    /// The wallet's scan goes on to block `tip` and its tree's root is found equal to a node's there: what it recorded is CHECKED.
    fn checked_to(&mut self, tip: u64) {
        self.store.set_last_scanned_height(tip).unwrap();
        self.store.mark_tree_verified().unwrap();
    }
}

fn text(report: &StatusReport) -> String {
    report.lines.iter().flat_map(|(_, l)| l.clone()).collect::<Vec<_>>().join("\n")
}

fn rng(seed: u64) -> StdRng {
    StdRng::seed_from_u64(seed)
}

// ---- the tests ----------------------------------------------------------------------------------------------------------------------------------------

/// WRONG BEHAVIOUR IT WOULD LET THROUGH: `status` handing the node every file of the outbox in one run (what `check_outbox` did: `settle_one` over each file), so the node
/// reads the outbox as a set and links the payments as one wallet's. Red on the code before Story 22.11. NEGATIVE CONTROL: the same three files through
/// `submit::settle_one` in a loop log three distinct nullifiers, so the comparison can fail.
#[test]
fn story_22_11_status_does_not_send_the_outbox_in_one_run() {
    let mut r = rig("one-run", 3);
    let node = Recording::default();
    let report = r.run(&node, None, &mut rng(1));
    assert_eq!(STATUS_ASKS_PER_RUN, 1);
    assert_eq!(node.nullifiers().len(), 1, "one payment's bytes in one run: {:?}", node.log.borrow());
    assert_eq!(node.calls(), 1, "an undecided answer is one question: the status call, and no evidence call");
    let lines: Vec<String> = report.lines.iter().map(|(_, l)| l.join(" ")).collect();
    assert_eq!(lines.iter().filter(|l| l.contains("Not asked in this run")).count(), 2, "{lines:?}");
    assert_eq!(lines.iter().filter(|l| l.as_str() == NOT_ASKED_IN_THIS_RUN).count(), 2);
    assert!(r.files.iter().all(|f| f.exists()) && r.archived().is_empty(), "nothing is archived or moved");
    assert_eq!((report.archived, report.kept), (0, 3), "the two not asked and the one asked (it answered nothing decided) all stay in the outbox");
    // The control: what the old `check_outbox` did.
    let old = Recording::default();
    for f in &r.files {
        wallet::submit::settle_one(f, &old, &mut r.store).unwrap();
    }
    assert_eq!(old.nullifiers().len(), 3, "control: asking each file hands the node all three");
}

/// WRONG BEHAVIOUR: the second node told a payment, or the height of a block a payment chose (Stories 21.11 and 21.23, as amended by D-836, may put ONLY a header range of
/// whole aligned windows to the second node, never one height). Five runs, each over a different state of the outbox, and the second transport's log is empty in all
/// five. A source guard keeps a call on the second node's transport out of `status.rs` and `submit.rs`.
#[test]
fn story_22_11_the_second_node_is_never_asked_a_height_a_payment_chose() {
    let rng = &mut rng(2);
    // (1) one undecided payment.
    let mut r = rig("second-1", 1);
    let (first, second) = (Recording::default(), Recording::default());
    let report = r.run(&first, Some(&second), rng);
    assert_eq!((first.calls(), second.calls()), (1, 0), "the first node is asked about the one undecided payment; the second nothing");
    assert!(report.second_node.as_deref().is_some_and(|l| l.contains("was not asked about any payment")));
    // (2) one the first node calls pending.
    let mut r = rig("second-2", 1);
    let (first, second) = (Recording { pending: true, ..Default::default() }, Recording::default());
    r.run(&first, Some(&second), rng);
    assert_eq!((first.calls(), second.calls()), (1, 0), "a pending payment used to be asked of the second node too");
    // (3) one decided and deep in the scan.
    let mut r = rig("second-3", 1);
    r.scan_records(0, 1, false);
    r.checked_to(1 + ROLLBACK_CAP);
    let (first, second) = (Recording::default(), Recording::default());
    r.run(&first, Some(&second), rng);
    assert_eq!((first.calls(), second.calls()), (0, 0));
    // (4) one superseded in the scan.
    let mut r = rig("second-4", 1);
    r.scan_records(0, 1, true);
    r.checked_to(1 + ROLLBACK_CAP);
    let (first, second) = (Recording::default(), Recording::default());
    r.run(&first, Some(&second), rng);
    assert_eq!((first.calls(), second.calls()), (0, 0));
    // (5) a mixed outbox: one decided, two undecided.
    let mut r = rig("second-5", 3);
    r.scan_records(1, 1, false);
    r.checked_to(1 + ROLLBACK_CAP);
    let (first, second) = (Recording::default(), Recording::default());
    r.run(&first, Some(&second), rng);
    assert_eq!((first.calls(), second.calls()), (1, 0));
    assert!(!first.nullifiers().contains(&nullifier_of(&r.wires[1])), "the decided payment is not asked of anyone");
    // Source guard: no call of a method on the second node's transport. Stories 21.11 and 21.23 must keep it so for payments: a header range of whole aligned windows
    // (`grpc.rs`, Story 22.9) is the only question they may put to it, never one height and never a payment.
    for (name, src) in [("status.rs", include_str!("../src/status.rs")), ("submit.rs", include_str!("../src/submit.rs"))] {
        for call in ["inclusion_report", "status", "is_included", "submit", "inclusion"] {
            for who in ["second.", "second.transport."] {
                assert!(!src.contains(&format!("{who}{call}(")), "{name} calls {who}{call}");
            }
        }
        assert!(!src.contains("fn settle_two"), "{name}: settle_two is back");
    }
}

/// WRONG BEHAVIOUR: asking a node about a payment the wallet's own scan has already decided (the old order: node first, record afterwards). A recorded, checked, deep
/// payment is archived with ZERO calls on the node, the archive record keeps no claim (none was made) and holds the scan's record, and the line says no node was asked
/// (never "did not answer": nothing was asked to answer). The same for a superseded record.
#[test]
fn story_22_11_a_payment_the_scan_has_decided_is_archived_without_asking_any_node() {
    for (name, lost) in [("decided-included", false), ("decided-superseded", true)] {
        let mut r = rig(name, 1);
        r.scan_records(0, 1, lost);
        r.checked_to(1 + ROLLBACK_CAP);
        let node = Recording::default();
        let report = r.run(&node, None, &mut rng(3));
        assert_eq!(node.calls(), 0, "{name}: no node was asked");
        assert!(!r.files[0].exists(), "{name}: the outbox no longer holds it");
        let archived = r.archived();
        assert_eq!(archived.len(), 1, "{name}");
        assert_eq!(std::fs::read(&archived[0]).unwrap(), r.wires[0], "{name}: archived byte for byte");
        // Story 22.14: the archive's record is sealed under the wallet's key.
        let raw = std::fs::read(archived[0].with_extension("json")).unwrap();
        let raw = if wallet::seal::is_sealed(&raw) { r.store.local_key().unwrap().open(&raw).unwrap() } else { raw };
        let record: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(record["claims"].as_array().map(Vec::len), Some(0), "{name}: no node's word is kept: {record}");
        assert_eq!(record["outcome"].as_str(), Some(if lost { "superseded" } else { "included" }), "{name}");
        assert_eq!(record["scan"]["height"].as_u64(), Some(1), "{name}: the scan's record is kept");
        let t = text(&report);
        assert!(t.contains(NO_NODE_WAS_ASKED) && !t.contains("did not answer"), "{name}: {t}");
        assert_eq!((report.archived, report.kept), (1, 0), "{name}");
    }
}

/// WRONG BEHAVIOURS: (a) a record the scan made but not deeply enough archived, or asked about; (b) a record ABOVE the last checked block treated as the scan's decision.
/// A checked record at depth 49 is WAITING: zero calls, nothing archived, the line says the block and how many blocks remain. A record above the last checked block is
/// UNDECIDED: it is the one the node may be asked about.
#[test]
fn story_22_11_a_payment_the_scan_records_but_not_deeply_is_waiting_and_asks_nobody() {
    let mut r = rig("waiting", 1);
    r.scan_records(0, 1, false);
    r.checked_to(50);
    let node = Recording::default();
    let report = r.run(&node, None, &mut rng(4));
    assert_eq!(node.calls(), 0, "waiting asks nobody");
    assert!(r.files[0].exists() && r.archived().is_empty(), "nothing is archived");
    let t = text(&report);
    assert!(t.contains("block 1") && t.contains("1391 more block(s)") && t.contains(NO_NODE_WAS_ASKED), "{t}");
    assert_eq!((report.archived, report.kept), (0, 1));
    // A record above the last checked block: the scan has not decided it, so it is undecided and may be asked.
    let mut r = rig("unchecked", 1);
    r.scan_records(0, 1, false);
    let node = Recording::default();
    let report = r.run(&node, None, &mut rng(4));
    assert_eq!(node.calls(), 1, "an unchecked record decides nothing: the payment is undecided");
    assert!(!text(&report).contains(NOT_ASKED_IN_THIS_RUN), "it is the one asked");
}

/// WRONG BEHAVIOUR: a payment with no record not asked at all (so a payment waiting in a node's pool never gets its line), or asked with more than its own bytes or on a
/// shared request. Through the real transport (scripted socket): an undecided answer ends it after ONE `GetAgcPaymentStatus` request, a decided answer is exactly TWO (the
/// status and the evidence), each holding this payment's bytes and no other, and no request of any other path.
#[test]
fn story_22_11_a_payment_with_no_record_is_asked_by_name_on_its_own_connection() {
    #[derive(Clone, PartialEq, prost::Message)]
    struct Req {
        #[prost(bytes = "vec", tag = "1")]
        nullifier: Vec<u8>,
        #[prost(bytes = "vec", tag = "2")]
        payment: Vec<u8>,
        #[prost(bool, tag = "3")]
        with_evidence: bool,
    }
    #[derive(Clone, PartialEq, prost::Message)]
    struct Resp {
        #[prost(int32, tag = "1")]
        state: i32,
        #[prost(uint64, tag = "2")]
        included_height: u64,
        #[prost(uint64, tag = "3")]
        tip_height: u64,
        #[prost(uint64, tag = "4")]
        safe_depth: u64,
        #[prost(int32, tag = "5")]
        spent_by: i32,
    }
    use prost::Message;
    for (name, answer, requests) in [
        ("undecided", Resp { state: 0, included_height: 0, tip_height: 5_000, safe_depth: 1_440, spent_by: 0 }, 1usize),
        ("decided", Resp { state: 2, included_height: 7, tip_height: 5_000, safe_depth: 1_440, spent_by: 1 }, 2),
    ] {
        let mut r = rig(&format!("scripted-{name}"), 1);
        let seen: Arc<Mutex<Vec<(String, Vec<u8>, Vec<u8>)>>> = Default::default();
        let log = seen.clone();
        let transport = wallet::grpc::GrpcTransport::scripted(Box::new(move |path, bytes| {
            let req = Req::decode(bytes).unwrap();
            log.lock().unwrap().push((path.to_string(), req.payment, req.nullifier));
            Ok(answer.encode_to_vec())
        }));
        r.run(&transport, None, &mut rng(5));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), requests, "{name}: {:?}", seen.iter().map(|s| &s.0).collect::<Vec<_>>());
        for (path, payment, nullifier) in seen.iter() {
            assert!(path.ends_with("GetAgcPaymentStatus"), "{name}: no request of another path: {path}");
            assert_eq!(payment, &r.wires[0], "{name}: this payment's bytes");
            assert_eq!(nullifier.as_slice(), &nullifier_of(&r.wires[0])[..], "{name}: and its nullifier");
        }
        // The node's word decides nothing: no record, so nothing is archived whatever it said.
        assert!(r.files[0].exists() && r.archived().is_empty(), "{name}");
    }
}

/// WRONG BEHAVIOUR: the payment asked chosen by name order (the first file always), so a payment that stays undecided for a day starves every later one of its line, or
/// the draw skewed by the outbox order. 600 runs over three undecided payments with a seeded generator: each is asked about 200 times (150 to 250), and the first file by name
/// is not asked more than 250 times.
#[test]
fn story_22_11_the_payment_asked_is_a_fair_draw_and_the_outbox_order_does_not_decide_it() {
    let mut r = rig("fair-draw", 3);
    let node = Recording::default();
    let mut g = rng(6);
    for _ in 0..600 {
        r.run(&node, None, &mut g);
    }
    assert_eq!(node.calls(), 600, "one question a run");
    let mut by_name = r.files.clone();
    by_name.sort();
    for f in &r.files {
        let wire = std::fs::read(f).unwrap();
        let asked = node.log.borrow().iter().filter(|(_, n)| *n == nullifier_of(&wire)).count();
        assert!((150..=250).contains(&asked), "{} was asked {asked} times of 600", f.display());
        if *f == by_name[0] {
            assert!(asked <= 250, "the first file by name is not favoured: {asked}");
        }
    }
}

/// WRONG BEHAVIOURS: `--second-node` silently doing nothing (the user left believing a cross-check was made), or its sentence missing when the outbox is empty. The line is
/// printed once, names the node, says it was asked nothing about any payment, names Story 21.23's header comparison (amended by 21.23 after review), with and
/// without a payment in the outbox; and the binary still refuses a plaintext second address beyond this machine before anything.
#[test]
fn story_22_11_the_status_line_for_a_second_node_says_it_asked_nothing_and_names_the_scan_comparison() {
    let line = wallet::status::second_node_not_asked("b:1");
    assert!(line.starts_with("Your second node (b:1) was not asked about any payment: a node that is asked learns it (Story 22.11)."), "{line}");
    assert!(line.contains("Story 21.23") && line.contains("block hashes and note roots"), "{line}");
    for (name, n) in [("line-empty", 0usize), ("line-one", 1)] {
        let mut r = rig(name, n);
        let (first, second) = (Recording::default(), Recording::default());
        let report = r.run(&first, Some(&second), &mut rng(7));
        assert_eq!(report.second_node.as_deref(), Some(line.as_str()), "{name}: printed whether or not the outbox holds a payment");
        assert_eq!(second.calls(), 0);
        assert!(!text(&report).contains("b:1"), "{name}: no payment line names the second node");
    }
    assert!(rig("line-none", 1).run(&Recording::default(), None, &mut rng(7)).second_node.is_none(), "no second node, no line");
    // The binary: a plaintext second address beyond this machine is refused by name before anything is connected to.
    use std::io::Write;
    use std::process::{Command, Stdio};
    let r = rig("line-cli", 1);
    drop(r.store);
    let mut c = Command::new(env!("CARGO_BIN_EXE_agc-wallet"))
        .args(["--wallet", r.wallet_file.to_str().unwrap(), "--passphrase-stdin", "status", "--node", "127.0.0.1:1", "--second-node", "10.0.0.5:1", "--network", "main"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = c.stdin.take().unwrap().write_all(b"pw\n");
    let o = c.wait_with_output().unwrap();
    let said = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert!(!o.status.success() && said.contains("unencrypted beyond this machine") && said.contains("--allow-plaintext"), "{said}");
}

/// WRONG BEHAVIOUR: `status` ignoring the depth a TEST set on its transport (`Transport::test_final_depth`), so a short-chain harness (the fuzz target, the ten-node and
/// pruning-node tests) never archives, or the shipped default (`None`) archiving before `ROLLBACK_CAP` blocks. A record 6 blocks deep is archived with zero calls
/// when the transport says depth 5, and waits (zero calls, kept) under the default.
struct ShallowRecording(Recording);
impl Transport for ShallowRecording {
    fn submit(&self, wire: &[u8]) -> Result<(), TransportError> {
        self.0.submit(wire)
    }
    fn is_included(&self, wire: &[u8]) -> Result<bool, TransportError> {
        self.0.is_included(wire)
    }
    fn inclusion_report(&self, wire: &[u8]) -> Result<NodeClaim, TransportError> {
        self.0.inclusion_report(wire)
    }
    fn test_final_depth(&self) -> Option<u64> {
        Some(5)
    }
}

#[test]
fn story_22_11_a_test_depth_on_the_transport_is_the_depth_status_settles_at() {
    let mut r = rig("test-depth", 1);
    r.scan_records(0, 1, false);
    r.checked_to(7);
    let node = Recording::default();
    let report = r.run(&node, None, &mut rng(8));
    assert_eq!(node.calls(), 0, "the default depth waits and asks nobody");
    assert!(r.files[0].exists() && r.archived().is_empty(), "the default (None) depth keeps the payment");
    assert_eq!((report.archived, report.kept), (0, 1));
    let shallow = ShallowRecording(Recording::default());
    let report = r.run(&shallow, None, &mut rng(8));
    assert_eq!(shallow.0.calls(), 0, "a test depth settles from the scan alone");
    assert!(!r.files[0].exists() && r.archived().len() == 1, "archived at the test depth");
    assert_eq!((report.archived, report.kept), (1, 0));
}

/// WRONG BEHAVIOUR: the decision-first rewrite leaking into `confirm`, which `agc_pay confirm` and the ten-node harness call: `submit::confirm` must still ask the node it is given
/// (once for the status question), and archive on a deep record as before.
#[test]
fn story_22_11_confirm_still_asks_the_node_it_is_given() {
    let mut r = rig("confirm", 1);
    r.scan_records(0, 1, false);
    r.checked_to(1 + ROLLBACK_CAP);
    let node = Recording::default();
    let confirmation = wallet::submit::confirm(&r.files[0], &node, &mut r.store).unwrap();
    assert_eq!(confirmation, Confirmation::Included);
    assert_eq!(node.calls(), 1, "confirm asks its transport: {:?}", node.log.borrow());
    assert!(!r.files[0].exists() && r.archived().len() == 1, "and archives on the deep record");
}

/// WRONG BEHAVIOUR: documents that keep saying `status` hands the node the whole outbox, or sends a second node a payment, or claim two nodes confirm one. The two documents
/// say "one undecided payment", say no second node is asked, keep "confirmed by two nodes" only in a sentence that says it is gone, and none of the Story 22.11 lines says
/// the wallet "hides" anything.
#[test]
fn story_22_11_the_docs_say_what_status_sends() {
    let ux = include_str!("../../docs/wallet/wallet-ux.md");
    let design = include_str!("../../docs/design.md");
    for (name, doc) in [("wallet-ux.md", ux), ("design.md", design)] {
        assert!(doc.contains("one undecided payment"), "{name} says what status sends: one undecided payment");
        assert!(!doc.contains("also to a second node"), "{name}");
        for line in doc.lines().filter(|l| l.to_lowercase().contains("confirmed by two nodes")) {
            assert!(line.contains("There is no") || line.contains("is gone") || line.contains("history"), "{name}: a line still says two nodes confirm: {line}");
        }
        for line in doc.lines().filter(|l| l.contains("22.11")) {
            assert!(!line.contains("hides") && !line.contains("hidden"), "{name}: {line}");
        }
    }
    assert!(ux.contains("never a second node anything about a payment") && ux.contains("asks it NOTHING about any payment"), "wallet-ux.md rule 3 and section 6.5");
    // The interim loss this story stated (no second node compared, so the archive rested on the first node alone) was closed by Story 21.23, which replaced the
    // sentence with the header comparison at the common tip (owed run, 2026-12-10): what must be stated now is that comparison, which names no payment.
    assert!(ux.contains("compare the two nodes by block hash and note root") && ux.contains("NEVER a payment"), "the comparison that replaced the interim loss is stated");
    assert!(design.contains("**stated, Story 22.11**") && !design.contains("**not yet accepted** (Story 22.11)"), "the design rows say stated, never accepted");
}
