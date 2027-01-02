//! `receipt PAYMENT --node HOST:PORT`: an ordinary payment is decided by the wallet's own scan, so `status` asks no node about it and no evidence is kept. The
//! receipt asks ONE node for it, once, and only when nothing else stands in the way. These run the real binary against a node on a loopback port that answers
//! with bytes the test chose. Each comment names the wrong behaviour the test would let through. `[CANDIDATE]`.
#[path = "common/stub.rs"]
mod stub;

use prost::Message;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use stub::{serve, CtOut, CtReq, CtResp, EncBlock, EncOut, EncResp, Handler};

use agc_constants::{agc_network_leaf, Network};
use wallet::evidence::{forge_for_test, network_byte, Evidence, Listed};
use wallet::hash::{Field, Hasher};
use wallet::inclusion::PaymentWatch;
use wallet::keys::Address;
use wallet::pair_pay::{OFF_NULLIFIER, OFF_OUT0, OFF_OUT1};
use wallet::send::Paid;
use wallet::store::{Kdf, SentRecord, Spend, Store, TreeBlock};
use wallet::submit::{EvidenceState, Inclusion, NodeClaim};
use wallet::{archive, receipt, route};

const NET: Network = Network::LocalNet;
/// The height `forge_for_test` writes in its header.
const HEIGHT: u64 = 7;
/// Leaf 0 is the network's first leaf; the payment's outputs are the next two.
const FIRST_LEAF: u64 = 1;
/// Deep enough for `status` to archive the payment.
const DEEP: u64 = 1_440;
const CHANGE: Field = [0x28; 32];

/// What the wallet's scan saw of the payment.
#[derive(Clone, Copy, PartialEq)]
enum Scan {
    Nothing,
    Deep,
    Superseded,
    Unchecked,
}

struct Rig {
    wallet: PathBuf,
    id: String,
    wire: Vec<u8>,
    file: PathBuf,
    commitment: Field,
    evidence: Evidence,
}

impl Rig {
    fn receipt_file(&self) -> PathBuf {
        self.wallet.parent().unwrap().join(format!("{}.{}", self.id, receipt::EXTENSION))
    }
}

/// A wallet with one payment it built (a sent record and its sealed file in `outbox/`), and what its scan saw of it. No proof is made: nothing here reads one.
fn rig(name: &str, scan: Scan) -> Rig {
    let dir = std::env::temp_dir().join(format!("agc-receipt-evidence-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let wallet = dir.join("w.agcw");
    let address = Address { pk: [1u8; 32], pk_d: [2u8; 32] };
    let mut store = Store::create(&wallet, "pw", Kdf::TESTING, &[9u8; 16], NET, &address, true).unwrap();

    let paid = Paid { recipient: Address { pk: [0x11; 32], pk_d: [0x22; 32] }, amount: 5_000_000_000, rseed: [0x33; 32], stamp: 4 };
    let commitment = receipt::commitment_of(&paid.recipient.pk, paid.amount, &paid.rseed, paid.stamp).unwrap();
    let mut wire = vec![0x0Bu8; wallet::pair_pay::WIRE_LEN];
    wire[OFF_OUT0..OFF_OUT0 + 32].copy_from_slice(&commitment);
    wire[OFF_OUT1..OFF_OUT1 + 32].copy_from_slice(&CHANGE);
    let key = store.local_key().unwrap();
    let file = route::write_outbox(&route::outbox_dir(&wallet), &wire, &key).unwrap();
    let sent = SentRecord { paid, commitment, change_commitment: CHANGE, payment: route::payment_name(&wire), network: NET, anchor_height: None, anchor_leaves: None };
    store.record_sent(&[sent]).unwrap();
    let evidence = forge_for_test(network_byte(NET), &wire, 1, 3);

    if scan != Scan::Nothing {
        let mut h = Hasher::new().unwrap();
        let first = agc_network_leaf(NET);
        for height in 1..HEIGHT {
            let genesis_leaf = (height == 1).then_some(&first);
            let tree = TreeBlock { hasher: &mut h, first_index: FIRST_LEAF, leaves: &[], genesis_leaf };
            store.apply_scanned_block_spending(height, &[height as u8; 32], &[], Some(tree), &[]).unwrap();
        }
        // A superseded payment: the block lists its nullifier and holds neither output.
        let leaves: [Field; 2] = if scan == Scan::Superseded { [[0x0C; 32], [0x0D; 32]] } else { [commitment, CHANGE] };
        let nullifier: Field = wire[OFF_NULLIFIER..OFF_NULLIFIER + 32].try_into().unwrap();
        let mut watch = PaymentWatch::default();
        assert!(watch.add(&wire, &file));
        let matches = watch.match_block(FIRST_LEAF, &leaves, &[nullifier]);
        let tree = TreeBlock { hasher: &mut h, first_index: FIRST_LEAF, leaves: &leaves, genesis_leaf: None };
        let spend = Spend { commitment: nullifier.map(|b| !b), nullifier };
        if scan == Scan::Unchecked {
            // The tree is checked below the payment's block and not at it.
            store.mark_tree_verified().unwrap();
        }
        store.apply_scanned_block_matching(HEIGHT, &evidence.block_hash, &[], Some(tree), &[spend], &matches, "127.0.0.1:1").unwrap();
        if scan != Scan::Unchecked {
            store.set_last_scanned_height(HEIGHT + DEEP).unwrap();
            store.mark_tree_verified().unwrap();
        }
        store.flush().unwrap();
    }
    let id = route::payment_name(&wire);
    drop(store);
    Rig { wallet, id, wire, file, commitment, evidence }
}

// ---- the node ------------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, PartialEq, prost::Message)]
struct StatusReq {
    #[prost(bytes = "vec", tag = "1")]
    nullifier: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    payment: Vec<u8>,
    #[prost(bool, tag = "3")]
    with_evidence: bool,
}

#[derive(Clone, PartialEq, prost::Message)]
struct StatusReply {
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
    #[prost(bytes = "vec", tag = "6")]
    block_hash: Vec<u8>,
    #[prost(bytes = "vec", tag = "7")]
    header: Vec<u8>,
    #[prost(bytes = "vec", tag = "8")]
    payment_ids: Vec<u8>,
    #[prost(bytes = "vec", tag = "9")]
    two_input_ids: Vec<u8>,
    #[prost(bytes = "vec", tag = "10")]
    coinbase: Vec<u8>,
    #[prost(bytes = "vec", tag = "11")]
    list_roots: Vec<u8>,
    #[prost(uint32, tag = "12")]
    position: u32,
    #[prost(uint32, tag = "13")]
    position_list: u32,
}

fn included(e: Option<&Evidence>) -> StatusReply {
    let mut r = StatusReply { state: 2, included_height: HEIGHT, tip_height: HEIGHT + DEEP, safe_depth: DEEP, spent_by: 1, ..Default::default() };
    if let Some(e) = e {
        r.block_hash = e.block_hash.to_vec();
        r.header = e.header.clone();
        r.payment_ids = e.payment_ids.clone();
        r.two_input_ids = e.two_input_ids.clone();
        r.coinbase = e.coinbase.clone();
        r.list_roots = e.list_roots.clone();
        r.position = e.position;
        r.position_list = match e.listed {
            Listed::OneInput => 0,
            Listed::TwoInput => 1,
            Listed::NotInBlock => 2,
        };
    }
    r
}

/// Every request the node got: its method and its bytes.
type Log = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

/// A node that answers a payment question with `status` and serves the block `hash` at `HEIGHT` with the payment's two leaves.
fn node(status: StatusReply, hash: Field, commitment: Field) -> (String, Log) {
    let log: Log = Default::default();
    let seen = log.clone();
    let handler: Handler = Arc::new(move |name: &str, bytes: &[u8]| {
        seen.lock().unwrap().push((name.to_string(), bytes.to_vec()));
        match name {
            "GetAgcPaymentStatus" => Ok(status.encode_to_vec()),
            "GetAgcEncryptedOutputs" => {
                let outputs = (0..2).map(|o| EncOut { offset: o, tag: o, trailer: vec![] }).collect();
                let block = EncBlock { height: HEIGHT, hash: hash.to_vec(), first_index: FIRST_LEAF, output_count: 2, outputs, nullifiers: vec![] };
                Ok(EncResp { tip_height: HEIGHT, tip_hash: hash.to_vec(), max_range: 32, max_outputs: 1 << 20, blocks: vec![block], next_height: HEIGHT + 1 }.encode_to_vec())
            },
            "GetAgcCiphertexts" => {
                let r = CtReq::decode(bytes).unwrap();
                let outputs = r.positions.iter().map(|&p| CtOut { offset: p, commitment: [commitment, CHANGE][p as usize].to_vec(), ciphertext: vec![0u8; wallet::enc::CT_LEN] }).collect();
                Ok(CtResp { height: r.height, hash: hash.to_vec(), max_positions: 4_096, outputs }.encode_to_vec())
            },
            other => Err(tonic::Status::unimplemented(format!("{other} is not served by this stub"))),
        }
    });
    (serve(handler), log)
}

fn honest(r: &Rig) -> (String, Log) {
    node(included(Some(&r.evidence)), r.evidence.block_hash, r.commitment)
}

/// The payment questions the node got.
fn asked(log: &Log) -> Vec<StatusReq> {
    log.lock().unwrap().iter().filter(|(n, _)| n == "GetAgcPaymentStatus").map(|(_, b)| StatusReq::decode(b.as_slice()).unwrap()).collect()
}

// ---- the binary ----------------------------------------------------------------------------------------------------------------------------

fn run(wallet: &Path, args: &[&str]) -> (bool, String, String) {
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

/// The refusal by `node`, with no file written.
fn refused(r: &Rig, node: &str, why: &str) {
    let (ok, out, err) = run(&r.wallet, &["receipt", &r.id, "--node", node]);
    assert!(!ok, "{out} {err}");
    assert!(err.contains(why), "wanted {why:?}: {out}{err}");
    assert!(!r.receipt_file().exists(), "no file is written: {err}");
}

// ---- the tests -----------------------------------------------------------------------------------------------------------------------------

/// The whole flow. Wrong behaviours: no receipt can be made of a payment the scan decided; `status` asks about it; `receipt` asks a node it was not given, or asks
/// twice; the file it writes does not check.
#[test]
fn a_payment_the_scan_decided_gets_its_receipt_from_one_question_to_the_node_named() {
    let r = rig("flow", Scan::Deep);
    let (addr, log) = honest(&r);

    let (ok, out, err) = run(&r.wallet, &["status", "--node", &addr, "--network", "local"]);
    assert!(ok, "{out} {err}");
    assert!(!r.file.exists(), "status archived it: {out}");
    assert!(asked(&log).is_empty(), "status asked about a payment the scan had decided");

    let (ok, out, err) = run(&r.wallet, &["receipt", &r.id]);
    assert!(!ok, "{out} {err}");
    assert!(err.contains(&format!("agc-wallet receipt {} --node HOST:PORT", r.id)) && err.contains("names this payment to that node"), "{err}");
    assert!(asked(&log).is_empty() && !r.receipt_file().exists());

    let (ok, out, err) = run(&r.wallet, &["receipt", &r.id, "--node", &addr]);
    assert!(ok, "{out} {err}");
    let line = format!("Asking your node ({addr}) once for the inclusion evidence of payment {}: this node now learns that somebody at this connection asks about this payment.", r.id);
    assert!(out.contains(&line), "{out}");
    assert!(out.find(&line) < out.find("Wrote "), "said before the file is written: {out}");
    assert!(out.contains("it is kept in this file only"), "{out}");
    let questions = asked(&log);
    assert_eq!(questions.len(), 1, "asked once");
    assert!(questions[0].with_evidence && questions[0].payment == r.wire, "about this one payment, for its evidence");
    assert!(r.receipt_file().exists());

    let (ok, out, err) = run(&r.wallet, &["check-receipt", r.receipt_file().to_str().unwrap(), "--node", &addr]);
    assert!(ok && out.contains("Receipt checked"), "{out} {err}");

    // A second time: the file is there, so nothing could be written and nothing is asked.
    let (ok, out, err) = run(&r.wallet, &["receipt", &r.id, "--node", &addr]);
    assert!(!ok && err.contains("already exists"), "{out} {err}");
    assert!(!out.contains("now learns"), "{out}");
    assert_eq!(asked(&log).len(), 1);
}

/// A payment still in `outbox/` (no `status` run yet) is found there. Wrong behaviour: the receipt needs an archived file.
#[test]
fn a_payment_still_in_the_outbox_gets_its_receipt_too() {
    let r = rig("outbox", Scan::Deep);
    let (addr, log) = honest(&r);
    let (ok, out, err) = run(&r.wallet, &["receipt", &r.id, "--node", &addr]);
    assert!(ok, "{out} {err}");
    assert_eq!(asked(&log).len(), 1);
    assert!(r.receipt_file().exists() && r.file.exists(), "and the payment's file is not moved");
}

/// Wrong behaviour: a node's word is taken for evidence. Each answer is refused by its own name and no file is written.
#[test]
fn an_answer_that_is_not_this_payments_evidence_in_the_scans_block_is_refused_and_writes_nothing() {
    let r = rig("lies", Scan::Deep);
    let net = network_byte(NET);

    // Consistent in itself and holding this payment, but another block than the scan's.
    let other_block = forge_for_test(net, &r.wire, 1, 4);
    assert_ne!(other_block.block_hash, r.evidence.block_hash);
    let mut other_wire = r.wire.clone();
    other_wire[0] ^= 1;
    let other_payment = forge_for_test(net, &other_wire, 1, 3);
    let mut tampered = r.evidence.clone();
    tampered.header[20] ^= 1;
    let not_in_block = Evidence { listed: Listed::NotInBlock, ..r.evidence.clone() };

    for (evidence, why) in [
        (Some(other_block), "not of the block this wallet's scan recorded"),
        (Some(other_payment), "transaction id is not the id at position"),
        (Some(tampered), "header does not hash to the block hash"),
        (Some(not_in_block), "says the payment is not in that block"),
        (None, "sent no inclusion evidence"),
    ] {
        let (addr, log) = node(included(evidence.as_ref()), r.evidence.block_hash, r.commitment);
        refused(&r, &addr, why);
        assert_eq!(asked(&log).len(), 1, "{why}");
    }
    // A node that is not there at all.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();
    refused(&r, &closed, "did not answer the question");
}

/// Wrong behaviour: a payment that can get no receipt is named to a node all the same.
#[test]
fn a_payment_that_can_get_no_receipt_is_never_named_to_the_node() {
    for (scan, why) in [
        (Scan::Nothing, "has not recorded payment"),
        (Scan::Superseded, "another payment spent"),
        (Scan::Unchecked, "above the last block whose note root a scan checked"),
    ] {
        let r = rig(&format!("refused-{}", scan as u8), scan);
        let (addr, log) = honest(&r);
        refused(&r, &addr, why);
        assert!(log.lock().unwrap().is_empty(), "{why}: the node was asked {:?}", log.lock().unwrap().iter().map(|(n, _)| n.clone()).collect::<Vec<_>>());
    }
    // No record of such a payment.
    let r = rig("refused-unknown", Scan::Deep);
    let (addr, log) = honest(&r);
    let (ok, out, err) = run(&r.wallet, &["receipt", "0123456789abcdef", "--node", &addr]);
    assert!(!ok && err.contains("no record of having built"), "{out} {err}");
    assert!(log.lock().unwrap().is_empty());
    // The payment's file is gone: there are no bytes to ask about.
    std::fs::remove_file(&r.file).unwrap();
    refused(&r, &addr, "is not in outbox/ or archive/");
    assert!(log.lock().unwrap().is_empty());
}

/// Wrong behaviour: a node is asked for evidence the wallet already holds.
#[test]
fn evidence_the_wallet_kept_makes_the_receipt_and_no_node_is_asked() {
    let r = rig("kept", Scan::Deep);
    let key = {
        let store = Store::open(&r.wallet, "pw").unwrap();
        store.local_key().unwrap()
    };
    let mut claim = NodeClaim::bare(Inclusion::Included);
    claim.block_hash = Some(r.evidence.block_hash);
    let checked = wallet::evidence::check(&r.evidence, &r.wire, network_byte(NET)).unwrap();
    claim.evidence = EvidenceState::Consistent(r.evidence.clone(), checked);
    archive::file_into(&r.file, &r.wire, &route::archive_dir(&r.wallet), "included", &[claim], Some(&key)).unwrap();

    let (addr, log) = honest(&r);
    let (ok, out, err) = run(&r.wallet, &["receipt", &r.id, "--node", &addr]);
    assert!(ok, "{out} {err}");
    assert!(out.contains(wallet::words::RECEIPT_ASKED_NOBODY) && out.contains("this wallet kept"), "{out}");
    assert!(!out.contains("now learns"), "{out}");
    assert!(log.lock().unwrap().is_empty());
    assert!(r.receipt_file().exists());
}
