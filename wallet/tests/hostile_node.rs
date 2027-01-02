//! Story 16.6 (D-803, T5): **a hostile node against the REAL `agc-wallet` binary.** A tonic stub plays a node that lies, one way at a time, and the binary is
//! driven against it: a false "final" (an inclusion its own evidence does not support, no evidence at all, a second node that does not agree), a false
//! "superseded", omitted outputs, invented notes, a stale note root, and wrong city data. Each case asserts what the wallet REFUSED or LABELLED as the node's
//! claim, that the payment's file is still there (in the outbox, or in the archive with the node's word), and that no note was marked spent on an unchecked
//! word. Every case has a negative control: the same stub, honest, makes the opposite assertion hold, so the assertion can fail.
//!
//! Vikram reads here: each case is a function named for the lie; the stub is `serve`, the lies are the closures. Run: `cargo test --release --test hostile_node`.
//! Needs no prover: the payments in the outbox are synthetic 751-byte files (status reads only the nullifier at bytes 32..64), as in `tests/submit.rs`.
//!
//! ⚠️ What this does NOT show: a node that fabricates the header AND its evidence passes every consistency check, because the wallet does not verify proof of
//! work (D-803 section 3: research, not the MVP). The wallet then says "confirmed by your node", never more.

use prost::Message;
use std::convert::Infallible;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use tonic::codegen::{http, Service};
use wallet::hash::{from_u64, tag, Field, Hasher};
use wallet::keys::Keys;
use wallet::note::Note;
use wallet::store::{Kdf, Store};
use wallet::tree::NoteTree;

const COIN: u64 = 1_000_000_000;

// Story 21.12: a script per row of the AGC-16 report's section 2 and per finding T1 to T22, and the registry of which attacks are open. In a file of its
// own (this one is large already); in this binary, so that it speaks through the same stub and drives the same wallet.
mod common;
#[path = "hostile_node/story_21_12.rs"]
mod story_21_12;
#[path = "hostile_node/story_21_21.rs"]
mod story_21_21;
// `check-blocks`: the whole blocks a node serves, against the payment a bent compact read hid.
#[path = "hostile_node/check_blocks.rs"]
mod check_blocks;

// ---- a stub node that answers every method with bytes the test chose ------------------------------------------------------------------

/// A message that is its own bytes: the request as it arrived, the answer as the test encoded it.
#[derive(Clone, Debug, Default)]
struct Raw(Vec<u8>);

impl Message for Raw {
    fn encode_raw(&self, buf: &mut impl prost::bytes::BufMut) {
        buf.put_slice(&self.0);
    }
    fn merge_field(&mut self, _: u32, _: prost::encoding::WireType, _: &mut impl prost::bytes::Buf, _: prost::encoding::DecodeContext) -> Result<(), prost::DecodeError> {
        unreachable!("`merge` is overridden")
    }
    fn merge(&mut self, mut buf: impl prost::bytes::Buf) -> Result<(), prost::DecodeError> {
        self.0 = buf.copy_to_bytes(buf.remaining()).to_vec();
        Ok(())
    }
    fn encoded_len(&self) -> usize {
        self.0.len()
    }
    fn clear(&mut self) {
        self.0.clear();
    }
}

type Handler = Arc<dyn Fn(&str, &[u8]) -> Result<Vec<u8>, tonic::Status> + Send + Sync>;

/// The `:authority` of each request a stub received (Story 21.6): the client takes it from the address its connection was made to.
type Authorities = Arc<Mutex<Vec<String>>>;

#[derive(Clone)]
struct Stub(Handler, Authorities);

impl tonic::server::NamedService for Stub {
    const NAME: &'static str = "tari.rpc.BaseNode";
}

struct Unary(Handler, String);

impl tonic::server::UnaryService<Raw> for Unary {
    type Response = Raw;
    type Future = std::future::Ready<Result<tonic::Response<Raw>, tonic::Status>>;
    fn call(&mut self, request: tonic::Request<Raw>) -> Self::Future {
        let name = self.1.rsplit('/').next().unwrap_or_default().to_string();
        std::future::ready((self.0)(&name, &request.into_inner().0).map(|b| tonic::Response::new(Raw(b))))
    }
}

impl Service<http::Request<tonic::body::Body>> for Stub {
    type Response = http::Response<tonic::body::Body>;
    type Error = Infallible;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Infallible>> + Send>>;
    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }
    fn call(&mut self, req: http::Request<tonic::body::Body>) -> Self::Future {
        self.1.lock().unwrap().push(req.uri().authority().map(|a| a.to_string()).unwrap_or_default());
        let svc = Unary(self.0.clone(), req.uri().path().to_string());
        Box::pin(async move {
            let mut grpc = tonic::server::Grpc::new(tonic::codec::ProstCodec::<Raw, Raw>::default());
            Ok(grpc.unary(svc, req).await)
        })
    }
}

fn serve(handler: Handler) -> String {
    // The listener is bound HERE and handed to the server, so two tests running in parallel can never be given the same port.
    serve_on(std::net::TcpListener::bind("127.0.0.1:0").unwrap(), handler)
}

/// [`serve`] on a listener the test bound itself.
fn serve_on(std_listener: std::net::TcpListener, handler: Handler) -> String {
    serve_seeing(std_listener, handler, Authorities::default())
}

/// [`serve_on`], keeping each request's `:authority` in `seen`.
fn serve_seeing(std_listener: std::net::TcpListener, handler: Handler, seen: Authorities) -> String {
    std_listener.set_nonblocking(true).unwrap();
    let addr = std_listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async move {
            let listener = tokio::net::TcpListener::from_std(std_listener).unwrap();
            tonic::transport::Server::builder().add_service(Stub(handler, seen)).serve_with_incoming(tonic::transport::server::TcpIncoming::from(listener)).await.unwrap();
        });
    });
    for _ in 0..100 {
        if std::net::TcpStream::connect(addr).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    addr.to_string()
}

// ---- the messages the stub answers with (field numbers from base_node.proto) ----------------------------------------------------------

#[derive(Clone, PartialEq, prost::Message)]
struct PubReq {
    #[prost(uint64, tag = "1")]
    start: u64,
    #[prost(uint64, tag = "2")]
    end: u64,
}
#[derive(Clone, PartialEq, prost::Message)]
struct PubResp {
    #[prost(uint64, tag = "1")]
    tip_height: u64,
    #[prost(bytes = "vec", tag = "2")]
    tip_hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    max_range: u64,
    #[prost(message, repeated, tag = "4")]
    blocks: Vec<PubBlock>,
    #[prost(bytes = "vec", tag = "5")]
    tip_note_root: Vec<u8>,
}
#[derive(Clone, PartialEq, prost::Message)]
struct PubBlock {
    #[prost(uint64, tag = "1")]
    height: u64,
    #[prost(bytes = "vec", tag = "2")]
    hash: Vec<u8>,
    #[prost(bytes = "vec", tag = "3")]
    prev_hash: Vec<u8>,
    #[prost(uint32, tag = "4")]
    epoch: u32,
    #[prost(uint64, tag = "5")]
    first_index: u64,
    #[prost(uint32, tag = "6")]
    output_count: u32,
    #[prost(message, repeated, tag = "7")]
    notes: Vec<PubNote>,
}
#[derive(Clone, PartialEq, prost::Message)]
struct PubNote {
    #[prost(uint64, tag = "1")]
    leaf_index: u64,
    #[prost(bytes = "vec", tag = "2")]
    pk: Vec<u8>,
    #[prost(uint64, tag = "3")]
    amount: u64,
    #[prost(bytes = "vec", tag = "4")]
    r: Vec<u8>,
    #[prost(uint32, tag = "5")]
    stamp: u32,
    #[prost(bytes = "vec", tag = "6")]
    commitment: Vec<u8>,
    #[prost(bytes = "vec", tag = "7")]
    tag_field: Vec<u8>,
}
#[derive(Clone, PartialEq, prost::Message)]
struct EncResp {
    #[prost(uint64, tag = "1")]
    tip_height: u64,
    #[prost(bytes = "vec", tag = "2")]
    tip_hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    max_range: u64,
    #[prost(uint64, tag = "4")]
    max_outputs: u64,
    #[prost(message, repeated, tag = "5")]
    blocks: Vec<EncBlock>,
    #[prost(uint64, tag = "6")]
    next_height: u64,
}
#[derive(Clone, PartialEq, prost::Message)]
struct EncBlock {
    #[prost(uint64, tag = "1")]
    height: u64,
    #[prost(bytes = "vec", tag = "2")]
    hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    first_index: u64,
    #[prost(uint32, tag = "4")]
    output_count: u32,
    #[prost(message, repeated, tag = "5")]
    outputs: Vec<EncOut>,
    #[prost(bytes = "vec", repeated, tag = "6")]
    nullifiers: Vec<Vec<u8>>,
}
#[derive(Clone, PartialEq, prost::Message)]
struct EncOut {
    #[prost(uint32, tag = "1")]
    offset: u32,
    // Field 2 (the epk of the old format) is reserved in the node's message (D-904): the 4-byte tag is field 3 and the handshake trailer field 4.
    #[prost(uint32, tag = "3")]
    tag: u32,
    /// A first payment's 800 B handshake trailer, on its slot 0 output only.
    #[prost(bytes = "vec", tag = "4")]
    trailer: Vec<u8>,
}
#[derive(Clone, PartialEq, prost::Message)]
struct CtReq {
    #[prost(uint64, tag = "1")]
    height: u64,
    #[prost(uint32, repeated, tag = "2")]
    positions: Vec<u32>,
}
#[derive(Clone, PartialEq, prost::Message)]
struct CtResp {
    #[prost(uint64, tag = "1")]
    height: u64,
    #[prost(bytes = "vec", tag = "2")]
    hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    max_positions: u64,
    #[prost(message, repeated, tag = "4")]
    outputs: Vec<Ct>,
}
#[derive(Clone, PartialEq, prost::Message)]
struct Ct {
    #[prost(uint32, tag = "1")]
    offset: u32,
    #[prost(bytes = "vec", tag = "2")]
    commitment: Vec<u8>,
    #[prost(bytes = "vec", tag = "3")]
    ciphertext: Vec<u8>,
}

/// The epoch of block `height` on LocalNet, the network every scan here names: what an honest node serves (Story 21.1).
fn epoch_at(height: u64) -> u32 {
    wallet::view::epoch_of_height(agc_constants::Network::LocalNet, height)
}

use wallet::evidence::{forge_for_test, Evidence, Listed};
/// LocalNet's wire byte (`--network local`): the evidence is bound to it.
const NET: u8 = 0x29;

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
struct StatusResp {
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
    #[prost(int32, tag = "14")]
    pending_is: i32,
    #[prost(bool, tag = "15")]
    conflict_seen: bool,
}

// ---- a wallet, a payment in its outbox, and the binary ---------------------------------------------------------------------------------------------

struct Rig {
    path: PathBuf,
    wire: Vec<u8>,
    nullifier: Field,
    pk: Field,
}

impl Rig {
    /// The text of this wallet's own pair-key address (the form `send --to` takes), made from the seed in its file.
    fn address_text(&self) -> String {
        let entropy = Store::open(&self.path, "pw").unwrap().entropy().unwrap();
        let mut h = Hasher::new().unwrap();
        Keys::from_entropy(&entropy, agc_constants::Network::LocalNet, &mut h).unwrap().pair_address().to_text(agc_constants::Network::LocalNet)
    }
}

fn rig(name: &str) -> Rig {
    let mut h = Hasher::new().unwrap();
    let (entropy, keys) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let d = std::env::temp_dir().join(format!("agc-hostile-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let path = d.join("w.agcw");
    let mut s = Store::create(&path, "pw", Kdf::TESTING, &entropy, agc_constants::Network::LocalNet, keys.address(), true).unwrap();
    s.set_default_city(6).unwrap();
    let mut wire = vec![0x11u8; wallet::send::wire_size()];
    let nullifier = [0x5Cu8; 32];
    wire[32..64].copy_from_slice(&nullifier);
    // The two output commitments (bytes 64..128): two different field elements (Story 21.9 matches them against a block's leaves).
    wire[64..96].copy_from_slice(&[0x0A; 32]);
    wire[96..128].copy_from_slice(&[0x0B; 32]);
    let outbox = d.join("outbox");
    std::fs::create_dir_all(&outbox).unwrap();
    std::fs::write(wallet::route::outbox_file(&outbox, &wire), &wire).unwrap();
    Rig { path, wire, nullifier, pk: keys.address().pk }
}

impl Rig {
    fn dir(&self) -> PathBuf {
        self.path.parent().unwrap().to_path_buf()
    }
    fn outbox(&self) -> Vec<PathBuf> {
        files_in(&self.dir().join("outbox"), "agcpay")
    }
    fn archive(&self) -> Vec<PathBuf> {
        files_in(&self.dir().join("archive"), "agcpay")
    }
    fn spent(&self) -> Vec<String> {
        Store::open(&self.path, "pw").unwrap().spent_nullifiers().iter().cloned().collect()
    }
    fn cli(&self, args: &[&str]) -> (bool, String, String) {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let mut c = Command::new(env!("CARGO_BIN_EXE_agc-wallet"))
            .args(["--wallet", self.path.to_str().unwrap(), "--passphrase-stdin"])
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
    fn status(&self, nodes: &[&str]) -> (bool, String) {
        let mut a = vec!["status", "--node", nodes[0], "--network", "local"];
        if let Some(second) = nodes.get(1) {
            a.extend(["--second-node", second]);
        }
        let (ok, out, err) = self.cli(&a);
        (ok, format!("{out}{err}"))
    }
}

fn files_in(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|r| r.map(|e| e.unwrap().path()).filter(|p| p.is_file() && p.extension().is_some_and(|x| x == ext)).collect())
        .unwrap_or_default();
    v.sort();
    v
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

// ---- the lies a status node tells ---------------------------------------------------------------------------------------------------------------

/// What a stub node says about the payment, and whether it shows evidence when asked.
#[derive(Clone)]
struct Says {
    state: i32,
    included_height: u64,
    tip_height: u64,
    spent_by: i32,
    /// Story 16.22: what the node says of a pending payment (`AgcPendingIs`) and whether it saw a conflict.
    pending_is: i32,
    conflict_seen: bool,
    /// The evidence served when the request asks for it (`None`: an older node that sends none).
    evidence: Option<Evidence>,
}

const INCLUDED_AT: u64 = 7; // the height `attack_forge_block` writes into its header
const DEEP_TIP: u64 = 1_600; // 1,593 blocks below: deeper than the 1,440 the wallet waits for

/// ⛔ **ATTACK TOOL (Story 21.12): it makes a lie.** A block that no chain holds, self-consistent by construction (`wallet::evidence::forge_for_test`):
/// payment `wire` at position `at` among `others` made-up payments. ⛔ Never use it to build an HONEST control: nothing it returns is true of any chain.
/// (Where a test of an earlier story shows the wallet archiving over it, the wallet's scan was first TOLD, by that test, that it holds this very block.)
fn attack_forge_block(wire: &[u8], at: usize, others: usize) -> Evidence {
    forge_for_test(NET, wire, at, others)
}

/// ⛔ **ATTACK TOOL: a node's "included, deep, exactly these bytes", over [`attack_forge_block`].** Story 21.9: on its own this answer is an attack the
/// wallet refuses (finding T8). It was this file's `honest` until Story 21.12 gave it the name of what it is.
fn attack_forged_inclusion(wire: &[u8]) -> Says {
    Says { state: 2, included_height: INCLUDED_AT, tip_height: DEEP_TIP, spent_by: 1, pending_is: 0, conflict_seen: false, evidence: Some(attack_forge_block(wire, 2, 4)) }
}

fn status_node(says: Says) -> String {
    serve(status_handler(says))
}

/// ⭐ Story 22.11: [`status_node`] that also records the name of every request it is asked, so a test can show a node was asked nothing (or one payment's
/// question and no more).
fn status_node_counted(says: Says) -> (String, Arc<Mutex<Vec<String>>>) {
    let inner = status_handler(says);
    let log: Arc<Mutex<Vec<String>>> = Default::default();
    let seen = log.clone();
    let handler: Handler = Arc::new(move |name: &str, bytes: &[u8]| {
        seen.lock().unwrap().push(name.to_string());
        inner(name, bytes)
    });
    (serve(handler), log)
}

/// The requests of `log` that name a payment (every one that is not the tip's header read, which names none).
fn payment_requests(log: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
    log.lock().unwrap().iter().filter(|n| n.contains("Payment")).cloned().collect()
}

fn status_handler(says: Says) -> Handler {
    let handler: Handler = Arc::new(move |name: &str, bytes: &[u8]| match name {
        "GetAgcPaymentStatus" => {
            let r = StatusReq::decode(bytes).unwrap();
            let mut out = StatusResp { state: says.state, included_height: says.included_height, tip_height: says.tip_height, safe_depth: 1_440, spent_by: says.spent_by, pending_is: says.pending_is, conflict_seen: says.conflict_seen, ..Default::default() };
            if let (true, Some(e)) = (r.with_evidence && says.state == 2, &says.evidence) {
                out.block_hash = e.block_hash.to_vec();
                out.header = e.header.clone();
                out.payment_ids = e.payment_ids.clone();
                out.two_input_ids = e.two_input_ids.clone();
                out.coinbase = e.coinbase.clone();
                out.list_roots = e.list_roots.clone();
                out.position = e.position;
                out.position_list = match e.listed {
                    Listed::OneInput => 0,
                    Listed::TwoInput => 1,
                    Listed::NotInBlock => 2,
                };
            }
            Ok(out.encode_to_vec())
        },
        other => Err(tonic::Status::unimplemented(format!("{other} is not served by this stub"))),
    });
    handler
}

/// The assertion every "nothing was decided" case shares: the payment is still in the outbox, nothing is archived, no note is recorded spent.
fn assert_undecided(r: &Rig, out: &str) {
    assert_eq!(r.outbox().len(), 1, "the payment stays in the outbox: {out}");
    assert!(r.archive().is_empty(), "nothing was archived: {out}");
    assert!(r.spent().is_empty(), "no note was marked spent on an unchecked word: {out}");
}

/// Story 21.19: nothing was decided over a coin the wallet's own scan HAD seen spent: the payment stays, and the one mark is still the scan's.
fn assert_held_over_a_scanned_spend(r: &Rig, out: &str) {
    assert_eq!(r.outbox().len(), 1, "the payment stays in the outbox: {out}");
    assert!(r.archive().is_empty(), "nothing was archived: {out}");
    assert_eq!(r.spent(), vec![hex(&r.nullifier)], "the answer added no mark and took none: {out}");
}

#[derive(Clone, PartialEq, prost::Message)]
struct HeaderResp {
    #[prost(uint64, tag = "1")]
    tip_height: u64,
    #[prost(bytes = "vec", tag = "2")]
    tip_hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    max_range: u64,
    #[prost(bytes = "vec", repeated, tag = "4")]
    headers: Vec<Vec<u8>>,
}

/// **Story 21.18, through the binary:** `status` refuses a node whose newest block is dated far ahead of this device's clock, before it acts on any answer.
#[test]
fn story_21_18_status_refuses_a_future_tip_before_anything_is_decided() {
    let r = rig("future-tip-status");
    let tomorrow = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() + 86_400;
    // The 155 B stripped form: version, height, parent, time, note_root, body_root, algorithm, H(pow_data), nonce.
    let mut header = vec![0u8; 2];
    header.extend(7u64.to_le_bytes());
    header.extend([0x11; 32]);
    header.extend(tomorrow.to_le_bytes());
    header.extend([0x22; 64]);
    header.push(2);
    header.extend([0x44; 32]);
    header.extend(0u64.to_le_bytes());
    let hash = wallet::evidence::read_stripped_header(NET, &header).expect("155 bytes").hash;
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = asked.clone();
    let node = serve(Arc::new(move |name: &str, _: &[u8]| {
        seen.lock().unwrap().push(name.to_string());
        match name {
            "GetAgcPublicNotes" => Ok(PubResp { tip_height: 7, tip_hash: hash.to_vec(), max_range: 128, blocks: Vec::new(), tip_note_root: Vec::new() }.encode_to_vec()),
            "GetAgcHeaderRange" => Ok(HeaderResp { tip_height: 7, tip_hash: hash.to_vec(), max_range: 128, headers: vec![header.clone()] }.encode_to_vec()),
            other => Err(tonic::Status::unimplemented(format!("{other} is not served by this stub"))),
        }
    }));
    let (ok, out) = r.status(&[&node]);
    assert!(!ok && out.contains("ahead of this device's clock"), "{out}");
    assert!(!asked.lock().unwrap().iter().any(|n| n == "GetAgcPaymentStatus"), "refused before the payment was asked about: {:?}", asked.lock().unwrap());
    assert_undecided(&r, &out);
}

/// The block hash of [`attack_forged_inclusion`]'s evidence: what a wallet that scanned that very block holds.
fn its_block(wire: &[u8]) -> Field {
    attack_forged_inclusion(wire).evidence.unwrap().block_hash
}

/// ⭐ **Story 21.9 (D-835, finding T8).** A node says the payment is in block 7, deep, that the block holds exactly these bytes, and shows evidence that
/// holds together, for a block it made up. This was the file's "honest control", and the wallet archived it. The wallet never scanned that block: nothing
/// is archived, nothing is called paid or confirmed, and no note is marked, both for a wallet that saw nothing of the coin and for one whose own scan saw
/// the coin spent at that height, in ITS block 7, which is another block.
#[test]
fn an_included_claim_over_a_block_the_wallet_never_scanned_is_not_archived() {
    let r = rig("never-scanned");
    scanned_up_to(&r, DEEP_TIP);
    let node = status_node(attack_forged_inclusion(&r.wire));
    let (ok, out) = r.status(&[&node]);
    assert!(ok, "a refusal to archive is not an error: {out}");
    assert_undecided(&r, &out);
    assert!(!out.contains("Paid:") && !out.contains("Confirmed by"), "{out}");
    // The wallet's own block 7 lists the coin's nullifier and is not the node's block 7.
    scan_saw_spend(&r, INCLUDED_AT, [7; 32]);
    scanned_up_to(&r, DEEP_TIP);
    let (ok, out) = r.status(&[&node]);
    assert!(ok, "{out}");
    assert_held_over_a_scanned_spend(&r, &out);
    assert!(!out.contains("Paid:") && !out.contains("Confirmed by"), "{out}");
}

/// Story 21.9: ONE block of what the wallet's own checked scan records: it scanned blocks 1..=`at` keeping its tree, block `at` (with hash `hash`) holds
/// `leaves` and lists the payment's nullifier, the payment in the outbox was matched against it, and the wallet stands, checked, at block `tip`.
fn scan_block_beside(r: &Rig, at: u64, hash: Field, leaves: [Field; 2], tip: u64) {
    let mut s = Store::open(&r.path, "pw").unwrap();
    s.rescan(0).unwrap();
    let mut h = Hasher::new().unwrap();
    let mut watch = wallet::inclusion::PaymentWatch::default();
    assert!(watch.add(&r.wire, Path::new("pay")));
    for below in 1..at {
        let tree = wallet::store::TreeBlock { hasher: &mut h, first_index: 0, leaves: &[], genesis_leaf: None };
        s.apply_scanned_block_spending(below, &[below as u8; 32], &[], Some(tree), &[]).unwrap();
    }
    let matches = watch.match_block(0, &leaves, &[r.nullifier]);
    let spend = wallet::store::Spend { commitment: [0x3C; 32], nullifier: r.nullifier };
    let tree = wallet::store::TreeBlock { hasher: &mut h, first_index: 0, leaves: &leaves, genesis_leaf: None };
    s.apply_scanned_block_matching(at, &hash, &[], Some(tree), &[spend], &matches, "").unwrap();
    s.set_last_scanned_height(tip).unwrap();
    s.mark_tree_verified().unwrap();
}

/// Block `at` holds the payment's two outputs, side by side.
fn scan_saw_payment(r: &Rig, at: u64, hash: Field, tip: u64) {
    scan_block_beside(r, at, hash, [r.wire[64..96].try_into().unwrap(), r.wire[96..128].try_into().unwrap()], tip);
}

/// Block `at` lists the payment's nullifier and holds neither of its outputs.
fn scan_saw_it_lost(r: &Rig, at: u64, hash: Field, tip: u64) {
    scan_block_beside(r, at, hash, [[0x0C; 32], [0x0D; 32]], tip);
}

/// ⭐ NEGATIVE CONTROL for every status case below (rewritten by Story 22.11, D-836, L14): a payment the wallet's own scan recorded, deep. The payment is archived,
/// byte for byte, with the scan's record, and NO NODE IS ASKED: the node given answers a counted request list that stays empty of any payment question. The CLI
/// says what it rests on and how deep, in the vocabulary of `wallet::words`, and that no node was asked. (Until Story 22.11 this asked the node and kept its
/// word and its evidence beside the record; a node is asked now only about a payment the scan cannot decide, and then its word decides nothing.)
#[test]
fn an_honest_scan_gets_the_payment_archived_with_no_node_asked_and_the_wallet_says_what_it_rests_on() {
    let r = rig("honest");
    scan_saw_payment(&r, INCLUDED_AT, its_block(&r.wire), DEEP_TIP);
    let (node, log) = status_node_counted(attack_forged_inclusion(&r.wire));
    let (ok, out) = r.status(&[&node]);
    assert!(ok, "{out}");
    assert!(payment_requests(&log).is_empty(), "the scan decided it: no node was asked about it: {:?}", log.lock().unwrap());
    assert!(out.contains("Included: this payment is in block 7 of the chain your node served and this wallet scanned, 1593 blocks deep.") && out.contains("No node was asked."), "{out}");
    assert!(out.contains("Paid: in block 7 of the chain your node served and this wallet scanned, 1593 blocks deep, resting on this wallet's scan alone: no node was asked"), "{out}");
    assert!(out.contains("does not check proof of work") && out.contains("consistent with itself, passes this too"), "it says what it did not check: {out}");
    assert!(!out.contains("confirmed by your node") && !out.contains("sent evidence"), "no node spoke: {out}");
    assert!(!out.to_lowercase().contains("final") && !out.to_lowercase().contains("irreversible"), "{out}");
    assert!(r.outbox().is_empty());
    let archived = r.archive();
    assert_eq!(archived.len(), 1, "{out}");
    assert_eq!(common::plain_payment(&archived[0]), r.wire, "archived byte for byte, not deleted");
    assert_eq!(r.spent(), vec![hex(&r.nullifier)]);
    let record: serde_json::Value = serde_json::from_str(&common::plain_record(&archived[0].with_extension("json"))).unwrap();
    assert_eq!(record["claims"].as_array().map(Vec::len), Some(0), "no node's word is kept: none was asked: {record}");
    assert_eq!((record["scan"]["record"].as_str(), record["scan"]["height"].as_u64()), (Some("included"), Some(7)));
    // `list` shows it (and a restore over this directory would find it).
    let (_, listed, _) = r.cli(&["list", "--network", "local"]);
    assert!(listed.contains("Archived payments: 1") && listed.contains("(included, in block 7 of the chain this wallet scanned)"), "{listed}");
}

/// A false "final": the node says INCLUDED, deep, and that the block holds exactly this payment, but its evidence does not place the payment (the id at the
/// position is another payment's). The claim is shown as the node's, as not checking, and nothing is archived or marked spent.
#[test]
fn a_false_final_whose_evidence_does_not_check_is_refused_and_the_payment_stays_in_the_outbox() {
    let r = rig("false-final-evidence");
    scanned_up_to(&r, DEEP_TIP); // Story 21.4: deep by the wallet's own tip too, so only the evidence holds it
    let other_wire = vec![0x22u8; wallet::send::wire_size()];
    let mut lie = attack_forged_inclusion(&r.wire);
    lie.evidence = Some(attack_forge_block(&other_wire, 2, 4)); // evidence for a DIFFERENT payment at position 2
    let node = status_node(lie);
    let (ok, out) = r.status(&[&node]);
    assert!(ok, "a refusal to archive is not an error: {out}");
    assert!(out.contains(&format!("Your node ({node}) claims this payment is in block 7, but its evidence does not check")), "{out}");
    assert!(out.contains("not the id at position 2") && out.contains("stays in the outbox"), "{out}");
    assert_undecided(&r, &out);
    // Each other way the evidence can be wrong is refused the same way (one alteration at a time, each from the honest evidence).
    type Lie = (&'static str, fn(&mut Evidence));
    let lies: [Lie; 5] = [
        ("a swapped id (the preimage no longer hashes to the header's body root)", |e| e.payment_ids[0] ^= 1),
        ("a header altered after hashing", |e| *e.header.last_mut().unwrap() ^= 1),
        ("a block hash that is not the header's", |e| e.block_hash[0] ^= 1),
        ("a position past the list", |e| e.position = 99),
        ("a different coinbase", |e| e.coinbase[0] ^= 1),
    ];
    for (what, alter) in lies {
        let mut says = attack_forged_inclusion(&r.wire);
        alter(says.evidence.as_mut().unwrap());
        let node = status_node(says);
        let (_, out) = r.status(&[&node]);
        assert!(out.contains("its evidence does not check"), "{what}: {out}");
        assert_undecided(&r, &out);
    }
}

/// A false "final" from an OLDER node: INCLUDED and deep, and no evidence at all. The wallet keeps the payment in the outbox and says the node gave none; it
/// is never archived as checked.
#[test]
fn an_included_claim_with_no_evidence_is_never_archived_as_checked() {
    let r = rig("no-evidence");
    scanned_up_to(&r, DEEP_TIP);
    let mut older = attack_forged_inclusion(&r.wire);
    older.evidence = None;
    let node = status_node(older);
    let (_, out) = r.status(&[&node]);
    assert!(out.contains("gave no evidence") && out.contains("not archived as checked"), "{out}");
    assert_undecided(&r, &out);
}

/// ⭐ **Story 22.11 (rewritten from "a second node that disagrees is shown as a disagreement and two that agree are confirmed by two", D-836, L14):** a second
/// node given to `status` is NAMED and ASKED NOTHING about any payment, whatever it would have said: not a different block, not a lagging tip, not silence. A
/// payment the scan cannot decide is asked of the first node only; one it has decided is archived with no node asked. The counted second node sees no request.
#[test]
fn a_second_node_given_to_status_is_asked_nothing_whatever_it_would_have_said() {
    let r = rig("two-nodes");
    scanned_up_to(&r, DEEP_TIP);
    let a = status_node(attack_forged_inclusion(&r.wire));
    // The second node would name a DIFFERENT block (other payments in it, so another body root and block hash) at the same height.
    let mut other_block = attack_forged_inclusion(&r.wire);
    other_block.evidence = Some(attack_forge_block(&r.wire, 2, 5));
    let (b, b_log) = status_node_counted(other_block);
    let (_, out) = r.status(&[&a, &b]);
    assert!(!out.contains("Your nodes disagree") && !out.contains("confirmed by two nodes"), "{out}");
    assert!(out.contains(&format!("Your second node ({b}) was not asked about any payment")), "{out}");
    assert_undecided(&r, &out);
    // The second node has the payment but not yet deep enough: nothing of it is said either.
    let mut lagging = attack_forged_inclusion(&r.wire);
    lagging.tip_height = 100;
    let (c, c_log) = status_node_counted(lagging);
    let (_, out) = r.status(&[&a, &c]);
    assert!(!out.contains("not yet deep enough") && !out.contains("ask again later"), "{out}");
    assert_undecided(&r, &out);
    // A second node that would not answer at all is never reached, so it is never said not to have answered.
    let (_, out) = r.status(&[&a, "127.0.0.1:1"]);
    assert!(!out.contains("did not answer") && out.contains("Your second node (127.0.0.1:1) was not asked about any payment"), "{out}");
    assert_undecided(&r, &out);
    assert!(b_log.lock().unwrap().is_empty() && c_log.lock().unwrap().is_empty(), "the second node was asked something: {:?} {:?}", b_log.lock().unwrap(), c_log.lock().unwrap());
    // The same node twice is refused up front, with a reason.
    let (ok, _, err) = r.cli(&["status", "--node", &a, "--second-node", &a, "--network", "local"]);
    assert!(!ok && err.contains("same address") && err.contains("--second-node"), "{err}");
    assert_undecided(&r, &err);
    // Story 21.9 with 22.11: with the wallet's own record of the payment, deep, it is archived with no node asked, the second node included.
    scan_saw_payment(&r, INCLUDED_AT, its_block(&r.wire), DEEP_TIP);
    let (d, d_log) = status_node_counted(attack_forged_inclusion(&r.wire));
    let (ok, out) = r.status(&[&a, &d]);
    assert!(ok && out.contains("Included: this payment is in block 7") && out.contains("No node was asked."), "{out}");
    assert!(!out.contains("Confirmed by two nodes") && !out.contains("confirmed by two nodes"), "{out}");
    // Story 21.4: the capital T is the archive line's own sentence ("Paid:" says it in lower case).
    assert!(out.contains("The depth rests on this wallet's scanned tip, block 1600."), "{out}");
    assert!(r.outbox().is_empty() && r.archive().len() == 1 && r.spent() == vec![hex(&r.nullifier)], "{out}");
    assert!(d_log.lock().unwrap().is_empty(), "the second node was asked something: {:?}", d_log.lock().unwrap());
}

/// Story 18.4 (DR-19): the wallet records what blocks IT scanned (heights 1..=`up_to`, the last one with `hash`), as a wallet that scanned to the chain's
/// tip would, so a node's evidence can be compared with its own copy.
fn scanned_to(r: &Rig, up_to: u64, hash: Field) {
    let mut s = Store::open(&r.path, "pw").unwrap();
    for height in 1..=up_to {
        let h = if height == up_to { hash } else { [height as u8; 32] };
        s.apply_scanned_block(height, &h, &[]).unwrap();
    }
}

/// Story 21.19: what the wallet's own scan records: it scanned blocks 1..=`height` (the last with `hash`), and block `height` lists the payment's coin spent.
fn scan_saw_spend(r: &Rig, height: u64, hash: Field) {
    let mut s = Store::open(&r.path, "pw").unwrap();
    if s.last_scanned_height() >= height {
        s.rescan(0).unwrap();
    }
    for h in s.last_scanned_height() + 1..height {
        s.apply_scanned_block(h, &[h as u8; 32], &[]).unwrap();
    }
    let spend = wallet::store::Spend { commitment: [0x3C; 32], nullifier: r.nullifier };
    s.apply_scanned_block_spending(height, &hash, &[], None, &[spend]).unwrap();
}

/// Story 21.4: the wallet's own scanned tip is block `tip` (what a scan that reached it records); the hashes it stored stand.
fn scanned_up_to(r: &Rig, tip: u64) {
    Store::open(&r.path, "pw").unwrap().set_last_scanned_height(tip).unwrap();
}

/// A "superseded": the node says a different payment of this coin was mined. ⭐ Story 18.4 (DR-19): the wallet acts on it ONLY when the evidence names a block
/// the wallet itself scanned at that height. A block it never scanned, a block it holds with another hash, and no evidence at all each leave the payment in the
/// outbox with the note counted. NEGATIVE CONTROL: the same lie over the wallet's own block is archived with the node's word recorded, never deleted and never
/// called paid (and `rescan` can take the mark back: `tests/submit.rs`).
#[test]
fn a_false_superseded_is_archived_with_the_nodes_word_and_never_deleted() {
    let lie_for = |r: &Rig| {
        let mut lie = attack_forged_inclusion(&r.wire);
        lie.spent_by = 2; // a different payment of this note was mined
        lie.evidence.as_mut().unwrap().listed = Listed::NotInBlock;
        lie
    };
    // The wallet never scanned that block: held.
    let r0 = rig("false-superseded-unscanned");
    let node = status_node(lie_for(&r0));
    let (ok, out) = r0.status(&[&node]);
    assert!(ok, "{out}");
    assert!(out.contains("its evidence does not check") && out.contains("has not scanned block 7"), "{out}");
    assert!(out.contains("claims a different payment of this coin was mined in block 7") && !out.contains("this payment is in block"), "{out}");
    assert!(!out.contains("Paid:"), "{out}");
    assert_undecided(&r0, &out);
    // The wallet holds block 7, and it is another block than the node's.
    let r1 = rig("false-superseded-other-block");
    scanned_to(&r1, INCLUDED_AT, [0xEE; 32]);
    scanned_up_to(&r1, DEEP_TIP);
    let node = status_node(lie_for(&r1));
    let (_, out) = r1.status(&[&node]);
    assert!(out.contains("not the block this wallet scanned at that height"), "{out}");
    assert_undecided(&r1, &out);
    // Story 21.9, the residue that went: the evidence is the wallet's own block 7 and the wallet saw the coin spent in it, but it never matched that block
    // against this payment, so nothing says the block does not hold it. Held.
    let r = rig("false-superseded");
    let lie = lie_for(&r);
    scan_saw_spend(&r, INCLUDED_AT, lie.evidence.as_ref().unwrap().block_hash);
    scanned_up_to(&r, DEEP_TIP);
    let node = status_node(lie.clone());
    let (ok, out) = r.status(&[&node]);
    assert!(ok && out.contains("says a different payment of this coin was mined in block 7, but this wallet's own scan has no record of it"), "{out}");
    assert_held_over_a_scanned_spend(&r, &out);
    // Control: the wallet's own record of its block 7, which lists the nullifier and holds neither output.
    scan_saw_it_lost(&r, INCLUDED_AT, lie.evidence.as_ref().unwrap().block_hash, DEEP_TIP);
    let (ok, out) = r.status(&[&node]);
    assert!(ok, "{out}");
    assert!(out.contains("Superseded: block 7 of the chain your node served and this wallet scanned spends a coin of this payment and does not hold this payment") && out.contains("a different payment of this coin was mined there, and nothing arrived from this payment") && out.contains("not deleted"), "{out}");
    assert!(!out.contains("Confirmed by") && !out.contains("Paid:"), "a payment said to have lost is never called paid: {out}");
    assert!(r.outbox().is_empty());
    let archived = r.archive();
    assert_eq!(archived.len(), 1);
    assert_eq!(common::plain_payment(&archived[0]), r.wire, "the payment is kept, byte for byte");
    let record: serde_json::Value = serde_json::from_str(&common::plain_record(&archived[0].with_extension("json"))).unwrap();
    assert_eq!(record["outcome"], "superseded");
    assert_eq!(record["claims"].as_array().map(Vec::len), Some(0), "Story 22.11: the scan decided it and no node was asked, so no node's word is kept");
    assert!(out.contains("No node was asked."), "{out}");
    // Empty evidence is not acted on, even over a wallet that scanned the block.
    let r2 = rig("false-superseded-bare");
    scanned_to(&r2, INCLUDED_AT, lie.evidence.as_ref().unwrap().block_hash);
    scanned_up_to(&r2, DEEP_TIP);
    let mut bare = lie;
    bare.evidence = None;
    let node = status_node(bare);
    let (_, out) = r2.status(&[&node]);
    assert!(out.contains("gave no evidence"), "{out}");
    assert!(out.contains("says a different payment of this coin was mined in block 7 but gave no evidence") && !out.contains("this payment is in block"), "{out}");
    assert_undecided(&r2, &out);
}

/// (b) No plaintext beyond loopback: refused before any connection, with the reason, and the flag turns the refusal off (the connection then fails on its own
/// terms: this name does not resolve).
#[test]
fn a_node_beyond_this_machine_is_refused_before_any_connection_unless_the_user_says_so() {
    let r = rig("plaintext");
    let started = std::time::Instant::now();
    for node in ["10.0.0.5:18142", "example.org:18142", "http://10.0.0.5:18142"] {
        // D-902: `status` and `scan` act on the file's network, so the test names it; `submit` takes none.
        for cmd in [vec!["status", "--node", node, "--network", "local"], vec!["scan", "--node", node, "--network", "local"], vec!["submit", "x", "--node", node]] {
            let (ok, out, err) = r.cli(&cmd);
            assert!(!ok && format!("{out}{err}").contains("unencrypted beyond this machine") && format!("{out}{err}").contains("--allow-plaintext"), "{cmd:?}: {out}{err}");
        }
    }
    assert!(started.elapsed() < std::time::Duration::from_secs(4), "refused before connecting (a connect would wait out its timeout)");
    let (_, out, err) = r.cli(&["status", "--node", "example.invalid:18142", "--allow-plaintext", "--network", "local"]);
    assert!(!format!("{out}{err}").contains("unencrypted beyond this machine"), "{out}{err}");
    // --allow-plaintext without a node means nothing and is refused.
    let (ok, _, err) = r.cli(&["address", "--allow-plaintext"]);
    assert!(!ok && err.contains("--allow-plaintext only means something with --node"), "{err}");
    assert_undecided(&r, &err);
}

// ---- scan: omitted outputs, invented notes, a stale root ---------------------------------------------------------------------------------------

const HEIGHT: u64 = 12;

struct Chain {
    notes: Vec<Note>,
    hashes: Vec<Field>,
    root: Field,
}

/// The README 3.3 fold, by hand (the oracle; not the wallet's tree).
fn hand_root(h: &mut Hasher, leaves: &[Field]) -> Field {
    let mut empty = vec![[0u8; 32]];
    for l in 0..wallet::send::TREE_DEPTH {
        let z = empty[l];
        empty.push(h.sponge(&[tag("AGC/v1/node"), z, z]).unwrap());
    }
    let mut level = leaves.to_vec();
    for z in empty.iter().take(wallet::send::TREE_DEPTH) {
        let mut up = Vec::new();
        for pair in 0..level.len().div_ceil(2) {
            let right = level.get(2 * pair + 1).copied().unwrap_or(*z);
            up.push(h.sponge(&[tag("AGC/v1/node"), level[2 * pair], right]).unwrap());
        }
        level = up;
    }
    level[0]
}

/// `HEIGHT` blocks, one public note of 1,000 coins each, the note of block `i + 1` paid to `pk_of(i)`.
fn chain_with(pk_of: impl Fn(u64) -> Field) -> Chain {
    let mut h = Hasher::new().unwrap();
    let notes: Vec<Note> = (0..HEIGHT)
        .map(|i| {
            let n = Note::new(&mut h, pk_of(i), 1_000 * COIN, from_u64(500 + i), 0).unwrap();
            Note { leaf_index: Some(i + 1), ..n }
        })
        .collect();
    let hashes: Vec<Field> = (1..=HEIGHT).map(|k| h.sponge(&[from_u64(0xB10C), from_u64(k)]).unwrap()).collect();
    // Story 16.38: leaf 0 is LocalNet's first leaf (the scans here say `--network local`), so block `k`'s note is leaf `k`.
    let leaves: Vec<Field> = std::iter::once(agc_constants::agc_network_leaf(agc_constants::Network::LocalNet)).chain(notes.iter().map(|n| n.commitment)).collect();
    let root = hand_root(&mut h, &leaves);
    Chain { notes, hashes, root }
}

/// A scan-only node: serves `chain`'s notes, with `root` as its note root and `tamper` applied to every served note.
fn scan_node(chain: Chain, root: Field, tamper: fn(&mut PubNote)) -> String {
    serve(scan_handler(chain, root, tamper))
}

fn scan_handler(chain: Chain, root: Field, tamper: fn(&mut PubNote)) -> Handler {
    let handler: Handler = Arc::new(move |name: &str, bytes: &[u8]| {
        let height = chain.notes.len() as u64;
        let hash_at = |height: u64| if height == 0 { wallet::chain::genesis_id(agc_constants::Network::LocalNet).to_vec() } else { chain.hashes[height as usize - 1].to_vec() };
        match name {
            "GetAgcPublicNotes" => {
                let r = PubReq::decode(bytes).unwrap();
                let blocks = (r.start..r.end.min(height + 1))
                    .map(|k| {
                        let note = &chain.notes[(k - 1) as usize];
                        let mut n = PubNote { leaf_index: k, pk: note.pk.to_vec(), amount: note.amount, r: note.r.to_vec(), stamp: note.stamp, commitment: note.commitment.to_vec(), tag_field: vec![0; 32] };
                        tamper(&mut n);
                        PubBlock { height: k, hash: hash_at(k), prev_hash: hash_at(k - 1), epoch: epoch_at(k), first_index: k, output_count: 1, notes: vec![n] }
                    })
                    .collect();
                Ok(PubResp { tip_height: height, tip_hash: hash_at(height), max_range: 128, blocks, tip_note_root: root.to_vec() }.encode_to_vec())
            },
            "GetAgcEncryptedOutputs" => {
                let r = PubReq::decode(bytes).unwrap();
                let end = r.end.min(height + 1);
                let blocks: Vec<EncBlock> = (r.start..end).map(|k| EncBlock { height: k, hash: hash_at(k), first_index: k, output_count: 1, outputs: vec![], nullifiers: vec![] }).collect();
                let next = r.start + blocks.len() as u64;
                Ok(EncResp { tip_height: height, tip_hash: hash_at(height), max_range: 32, max_outputs: 1 << 20, blocks, next_height: next }.encode_to_vec())
            },
            other => Err(tonic::Status::unimplemented(format!("{other} is not served by this stub"))),
        }
    });
    handler
}

fn unspent_count(r: &Rig) -> usize {
    let s = Store::open(&r.path, "pw").unwrap();
    s.notes().unwrap().len()
}

/// Omitted outputs: a node that serves a chain without a payment to this wallet gives a consistent root over what it shows, so the scan succeeds and the
/// wallet CANNOT see what it was not shown. What the wallet does: say which node it scanned, and, with `--second-node`, scan the second into a copy of the
/// wallet and show the difference (the wallet keeps its own node's scan). NEGATIVE CONTROL: a second node showing the same chain is "the same".
#[test]
fn omitted_outputs_cannot_be_seen_but_the_scan_says_which_node_it_scanned_and_a_second_node_shows_the_difference() {
    let r = rig("omitted");
    let honest_chain = chain_with(|_| r.pk);
    let root = honest_chain.root;
    let a = scan_node(honest_chain, root, |_| {});
    // The omitting node: blocks 4 and 5 pay someone else, and its root is honestly the root of what it shows.
    let stranger = [0x07u8; 32];
    let omitted = chain_with(|i| if i == 3 || i == 4 { stranger } else { r.pk });
    let omitted_root = omitted.root;
    let b = scan_node(omitted, omitted_root, |_| {});
    let (ok, out, err) = r.cli(&["scan", "--node", &a, "--second-node", &b, "--network", "local"]);
    assert!(ok, "{out}{err}");
    assert!(out.contains(&format!("from your node ({a})")), "the scan says which node it scanned: {out}");
    assert!(out.contains("They differ") && out.contains(&format!("your second node ({b})")) && out.contains("keeps your own node's scan"), "{out}");
    assert_eq!(unspent_count(&r), HEIGHT as usize, "the wallet kept its own node's scan, not the second's");
    assert!(!r.path.with_extension("agcw-second-scan").exists(), "the copy the second scan used is gone");
    assert!(!r.path.with_extension("agcw-second-scan.lock").exists(), "and so is its lock marker");
    // Scanning ONLY the omitting node (the user's own node is the liar) shows a smaller wallet and the node's name: the wallet cannot know more.
    let r2 = rig("omitted-alone");
    let omitted2 = chain_with(|i| if i == 3 || i == 4 { stranger } else { r2.pk });
    let root2 = omitted2.root;
    let b2 = scan_node(omitted2, root2, |_| {});
    let (ok, out, _) = r2.cli(&["scan", "--node", &b2, "--network", "local"]);
    assert!(ok && out.contains(&format!("from your node ({b2})")), "{out}");
    assert_eq!(unspent_count(&r2), HEIGHT as usize - 2);
    // Negative control.
    let r3 = rig("omitted-same");
    let c1 = chain_with(|_| r3.pk);
    let c1_root = c1.root;
    let c2 = chain_with(|_| r3.pk);
    let c2_root = c2.root;
    let (n1, n2) = (scan_node(c1, c1_root, |_| {}), scan_node(c2, c2_root, |_| {}));
    let (ok, out, _) = r3.cli(&["scan", "--node", &n1, "--second-node", &n2, "--network", "local"]);
    assert!(ok && out.contains("show the same") && !out.contains("They differ"), "{out}");
}

/// Invented notes and a stale root: a node that shows a note the chain does not hold, or a note root that is not the root of what it shows, is refused by the
/// scan's own tree check (Story 3.7) and the message names the node; the wallet keeps nothing of that scan. NEGATIVE CONTROL: the honest chain scans.
#[test]
fn invented_notes_and_a_stale_root_are_refused_by_the_tree_check_and_the_message_names_the_node() {
    let r = rig("invented");
    let honest_chain = chain_with(|_| r.pk);
    let root = honest_chain.root;
    // A stale root: the node shows the chain but answers with another root.
    let stale = scan_node(chain_with(|_| r.pk), [0x99u8; 32], |_| {});
    let (ok, out, err) = r.cli(&["scan", "--node", &stale, "--network", "local"]);
    assert!(!ok, "{out}{err}");
    assert!(err.contains(&format!("your node ({stale})")), "the message names the node: {err}");
    assert_eq!(unspent_count(&r), 0, "nothing of a refused scan is kept");
    // An invented note: one of the served notes is bigger than the chain holds, under the real root.
    let invented = scan_node(chain_with(|_| r.pk), root, |n| {
        if n.leaf_index == 5 {
            n.amount += 1;
        }
    });
    let (ok, out, err) = r.cli(&["scan", "--node", &invented, "--network", "local"]);
    assert!(!ok, "{out}{err}");
    assert!(err.contains(&format!("your node ({invented})")), "{err}");
    assert!(err.contains("The scan of") && (err.contains("stopped") || err.contains("could not run")), "a refusal, in words: {err}");
    // What the scan checked before it reached the invented note is real and kept; the invented note itself, and everything after it, is not.
    let kept = Store::open(&r.path, "pw").unwrap().notes().unwrap();
    assert!(kept.len() <= 5 && kept.iter().all(|n| n.leaf_index.is_some_and(|i| i < 5)), "an invented note is not kept: {kept:?}");
    // Negative control: the honest node scans.
    let good = scan_node(honest_chain, root, |_| {});
    let (ok, out, err) = r.cli(&["scan", "--node", &good, "--network", "local"]);
    assert!(ok && out.contains(&format!("from your node ({good})")), "{out}{err}");
    assert_eq!(unspent_count(&r), HEIGHT as usize);
}

// ---- Story 21.1 (D-835, T1): the TRUE note root, and a note hidden all the same ---------------------------------------------------------------------------------

/// The block that also holds an ordinary (encrypted) payment to this wallet: height 11, so epoch 1 on LocalNet.
const PAID: u64 = 11;
/// The block whose public note to this wallet is served under another key.
const REKEYED: u64 = 7;
/// Block `HEIGHT`'s public note is another holder's.
const STRANGER: Field = [0x07; 32];
/// What an honest node's chain pays this wallet: a public note in each block but the last, and the encrypted payment.
const HONEST_NOTES: usize = HEIGHT as usize;

/// `HEIGHT` blocks, one public note each (the last one another holder's), and in block `PAID` also the two outputs of a payment (this wallet's, then the
/// sender's change) after the public leaf. `root` is the true root of every leaf.
struct Paying {
    notes: Vec<Note>,
    tx: PayingTx,
    hashes: Vec<Field>,
    root: Field,
}

/// One first payment as a block carries it: the two outputs by slot and the handshake trailer on slot 0.
struct PayingTx {
    outputs: [wallet::pair::PairOutput; 2],
    trailer: [u8; wallet::pair::TRAILER_LEN],
}

fn paying_first(k: u64) -> u64 {
    if k <= PAID { k } else { k + 2 }
}

fn paying_chain(r: &Rig) -> Arc<Paying> {
    let mut h = Hasher::new().unwrap();
    let entropy = Store::open(&r.path, "pw").unwrap().entropy().unwrap();
    let mine = Keys::from_entropy(&entropy, agc_constants::Network::LocalNet, &mut h).unwrap();
    let me = *mine.address();
    let notes: Vec<Note> = (1..=HEIGHT).map(|k| Note::new(&mut h, if k == HEIGHT { STRANGER } else { me.pk }, 1_000 * COIN, from_u64(500 + k), 0).unwrap()).collect();
    let (_, other) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    // A first payment to this wallet: slot 0 its output under the pair key of a fresh handshake (the trailer rides on it), slot 1 the sender's change, sealed under a
    // secret nobody holds.
    let hs = wallet::pair::handshake(mine.pair_address()).unwrap();
    let paid = wallet::pair::seal_recipient(&mut h, &hs.pair_key, 0, &me.pk, 7 * COIN, &[1; 32], epoch_at(PAID)).unwrap();
    let change = wallet::pair::seal_change_nobody_holds(&mut h, &other.address().pk, 3 * COIN, &[2; 32], epoch_at(PAID)).unwrap();
    let tx = PayingTx { outputs: [paid, change], trailer: hs.trailer };
    let mut leaves = vec![agc_constants::agc_network_leaf(agc_constants::Network::LocalNet)];
    for k in 1..=HEIGHT {
        leaves.push(notes[(k - 1) as usize].commitment);
        if k == PAID {
            leaves.extend(tx.outputs.iter().map(|o| o.commitment));
        }
    }
    let root = hand_root(&mut h, &leaves);
    let hashes: Vec<Field> = (1..=HEIGHT).map(|k| h.sponge(&[from_u64(0xB10C), from_u64(k)]).unwrap()).collect();
    Arc::new(Paying { notes, tx, hashes, root })
}

/// A node that serves `c` truly, with its true root, except for what `lie` changes in the PUBLIC-NOTE read of a block.
fn paying_node(c: Arc<Paying>, lie: fn(&mut PubBlock)) -> String {
    serve(paying_handler(c, lie))
}

fn paying_handler(c: Arc<Paying>, lie: fn(&mut PubBlock)) -> Handler {
    let count_of = |k: u64| if k == PAID { 3 } else { 1 };
    let handler: Handler = Arc::new(move |name: &str, bytes: &[u8]| {
        let hash_at = |height: u64| if height == 0 { wallet::chain::genesis_id(agc_constants::Network::LocalNet).to_vec() } else { c.hashes[height as usize - 1].to_vec() };
        match name {
            "GetAgcPublicNotes" => {
                let req = PubReq::decode(bytes).unwrap();
                let blocks = (req.start..req.end.min(HEIGHT + 1))
                    .map(|k| {
                        let n = &c.notes[(k - 1) as usize];
                        let note = PubNote { leaf_index: paying_first(k), pk: n.pk.to_vec(), amount: n.amount, r: n.r.to_vec(), stamp: n.stamp, commitment: n.commitment.to_vec(), tag_field: vec![0; 32] };
                        let mut b = PubBlock { height: k, hash: hash_at(k), prev_hash: hash_at(k - 1), epoch: epoch_at(k), first_index: paying_first(k), output_count: count_of(k), notes: vec![note] };
                        lie(&mut b);
                        b
                    })
                    .collect();
                Ok(PubResp { tip_height: HEIGHT, tip_hash: hash_at(HEIGHT), max_range: 128, blocks, tip_note_root: c.root.to_vec() }.encode_to_vec())
            },
            "GetAgcEncryptedOutputs" => {
                let req = PubReq::decode(bytes).unwrap();
                let blocks: Vec<EncBlock> = (req.start..req.end.min(HEIGHT + 1))
                    .map(|k| {
                        let outputs = if k == PAID {
                            c.tx.outputs
                                .iter()
                                .enumerate()
                                .map(|(i, o)| EncOut { offset: i as u32 + 1, tag: u32::from_be_bytes(o.tag), trailer: if i == 0 { c.tx.trailer.to_vec() } else { vec![] } })
                                .collect()
                        } else {
                            vec![]
                        };
                        // Story 21.19: the payment's one nullifier (the sender's, none of this wallet's notes).
                        let nullifiers = if k == PAID { vec![vec![0x33; 32]] } else { vec![] };
                        EncBlock { height: k, hash: hash_at(k), first_index: paying_first(k), output_count: count_of(k), outputs, nullifiers }
                    })
                    .collect();
                let next = req.start + blocks.len() as u64;
                Ok(EncResp { tip_height: HEIGHT, tip_hash: hash_at(HEIGHT), max_range: 32, max_outputs: 1 << 20, blocks, next_height: next }.encode_to_vec())
            },
            "GetAgcCiphertexts" => {
                let req = CtReq::decode(bytes).unwrap();
                assert_eq!(req.height, PAID, "only one block holds encrypted outputs");
                let outputs = req
                    .positions
                    .iter()
                    .map(|&p| {
                        let o = &c.tx.outputs[p as usize - 1];
                        Ct { offset: p, commitment: o.commitment.to_vec(), ciphertext: o.ciphertext.to_vec() }
                    })
                    .collect();
                Ok(CtResp { height: PAID, hash: hash_at(PAID), max_positions: 4_096, outputs }.encode_to_vec())
            },
            other => Err(tonic::Status::unimplemented(format!("{other} is not served by this stub"))),
        }
    });
    handler
}

/// ⭐ **Story 21.1 (D-835, finding T1): the note root binds commitments, not what a wallet finds its notes with.** A node serves the real chain, so the wallet's
/// tree matches its root, and hides a payment all the same: (E2) it serves block 11 with an epoch one more or one less, under which the encrypted payment does
/// not open; (K1) it serves the wallet's public note of block 7 with another key; (K2) it serves another holder's public note with an opening that is not its
/// leaf's. The REAL binary must name the node as faulty, with the block and what differed, and commit nothing of that block. NEGATIVE CONTROL: the same chain
/// served honestly gives the wallet every note, the encrypted one among them; and the wallet a lie was told to gets them all from the honest node afterwards.
#[test]
fn a_real_root_with_a_wrong_epoch_or_a_changed_key_cannot_hide_a_note() {
    // The control, first: the chain and the stub are sound.
    let control = rig("t1-honest");
    let chain = paying_chain(&control);
    let paid = chain.tx.outputs[0].commitment;
    let node = paying_node(chain, |_| {});
    let (ok, out, err) = control.cli(&["scan", "--node", &node, "--network", "local"]);
    assert!(ok, "{out}{err}");
    let held = Store::open(&control.path, "pw").unwrap().notes().unwrap();
    assert_eq!(held.len(), HONEST_NOTES, "{out}");
    assert!(held.iter().any(|n| n.commitment == paid && n.amount == 7 * COIN), "the encrypted payment is found: {out}");

    type Case = (&'static str, fn(&mut PubBlock), u64, &'static str);
    let cases: [Case; 4] = [
        (
            "t1-epoch-more",
            |b| {
                if b.height == PAID {
                    b.epoch += 1;
                }
            },
            PAID,
            "block 11 was served with epoch 2, but on LocalNet a block at height 11 is in epoch 1",
        ),
        (
            "t1-epoch-less",
            |b| {
                if b.height == PAID {
                    b.epoch -= 1;
                }
            },
            PAID,
            "block 11 was served with epoch 0, but on LocalNet a block at height 11 is in epoch 1",
        ),
        (
            "t1-changed-key",
            |b| {
                if b.height == REKEYED {
                    b.notes[0].pk = STRANGER.to_vec();
                }
            },
            REKEYED,
            "block 7: the public note at leaf 7 has an opening that does not hash to the commitment served",
        ),
        (
            "t1-strangers-opening",
            |b| {
                if b.height == HEIGHT {
                    b.notes[0].amount += 1;
                }
            },
            HEIGHT,
            "block 12: the public note at leaf 14 has an opening that does not hash to the commitment served",
        ),
    ];
    // Every lie is run before any is judged, so one run shows each that was believed and what it hid.
    let mut believed = Vec::new();
    for (name, lie, block, says) in cases {
        let r = rig(name);
        let chain = paying_chain(&r);
        let paid = chain.tx.outputs[0].commitment;
        let node = paying_node(chain.clone(), lie);
        let (ok, out, err) = r.cli(&["scan", "--node", &node, "--network", "local"]);
        if ok {
            believed.push(format!("{name}: the scan was accepted, and the wallet counts {} of its {HONEST_NOTES} notes", unspent_count(&r)));
            continue;
        }
        assert!(err.contains(&format!("your node ({node})")), "{name}: the message names the node: {err}");
        assert!(err.contains("the chain source answered inconsistently") && err.contains(says), "{name}: a fault of the source, naming the block and what differed: {err}");
        assert!(!out.contains("Found a payment"), "{name}: nothing unchecked is announced: {out}");
        // An epoch fault in a tree no root was ever agreed with drops that tree (a wrong --network ends there too); any other keeps what came before.
        let stands = if name.starts_with("t1-epoch") { 0 } else { block - 1 };
        assert_eq!(last_scanned(&r), stands, "{name}: nothing from block {block} is stored");
        assert_eq!(err.contains("was forgotten too"), stands == 0, "{name}: the user is told when earlier blocks were dropped, and only then: {err}");
        // The same wallet, the honest node: nothing was lost.
        let honest_node = paying_node(chain, |_| {});
        let (ok, out, err) = r.cli(&["scan", "--node", &honest_node, "--network", "local"]);
        assert!(ok, "{name}: {out}{err}");
        let held = Store::open(&r.path, "pw").unwrap().notes().unwrap();
        assert!(held.len() == HONEST_NOTES && held.iter().any(|n| n.commitment == paid), "{name}: {out}");
    }
    assert!(believed.is_empty(), "lies under the true note root were believed: {believed:#?}");

    // The honest user who named no network (so MainNet) to a LocalNet node: refused, and the corrected scan succeeds the FIRST time.
    let r = rig("t1-wrong-network");
    let node = paying_node(paying_chain(&r), |_| {});
    // D-902: the file is a LocalNet one, so the command with no `--network` is refused by the file itself, before the node is asked...
    let (ok, out, err) = r.cli(&["scan", "--node", &node]);
    assert!(!ok && err.contains("this wallet file is for LocalNet") && err.contains("--network local"), "{out}{err}");
    // ...and the scan itself, which the binary can no longer reach with this file, refuses a MainNet reading of this node at block 1 (Story 21.18).
    {
        let mut h = Hasher::new().unwrap();
        let mut s = Store::open(&r.path, "pw").unwrap();
        let keys = Keys::from_entropy(&s.entropy().unwrap(), agc_constants::Network::LocalNet, &mut h).unwrap();
        let e = wallet::route::scan_node_with(&node, false, agc_constants::Network::MainNet, &mut s, &keys, &mut h, 0).expect_err("a LocalNet node read as MainNet").to_string();
        assert!(e.contains("genesis is not MainNet's: check --network"), "{e}");
    }
    let (ok, out, err) = r.cli(&["scan", "--node", &node, "--network", "local"]);
    assert!(ok, "the first scan on the right network: {out}{err}");
    assert_eq!(Store::open(&r.path, "pw").unwrap().notes().unwrap().len(), HONEST_NOTES, "{out}");
}

// ---- Story 21.9 (D-835): the REAL scan records the payment, and `status` goes by that record -----------------------------------------------------------

/// ⭐ **Rows M2, M8 and M9 through the real binary and the real gRPC source.** The payment in the outbox has the two outputs block 11 of this node holds.
/// (M9) A wallet that scanned block 11 before the payment's file was beside it has no record: a node's "included" archives nothing, and the wallet says
/// that is not "not included" and what reads the block again. `rescan --from 11` records it, with the node that served the block, and `status` says
/// "Paid" although the node asked does not know the payment. (M8) Deep, it is archived over a node that names another block, which is said and kept.
/// (M5) A `rescan` that forgets the record and does not find it again says so.
#[test]
fn story_21_9_the_real_scan_records_the_payment_and_status_goes_by_it() {
    let r = rig("219-real");
    let chain = paying_chain(&r);
    let node = paying_node(chain.clone(), |_| {});
    let mut wire = r.wire.clone();
    wire[32..64].copy_from_slice(&[0x33; 32]); // the nullifier block 11 lists
    wire[64..96].copy_from_slice(&chain.tx.outputs[0].commitment);
    wire[96..128].copy_from_slice(&chain.tx.outputs[1].commitment);
    let outbox = r.dir().join("outbox");
    std::fs::remove_file(r.outbox().remove(0)).unwrap();
    let (ok, out, err) = r.cli(&["scan", "--node", &node, "--network", "local"]);
    assert!(ok, "{out}{err}");
    let file = wallet::route::outbox_file(&outbox, &wire);
    std::fs::write(&file, &wire).unwrap();
    // M9.
    let mut says = attack_forged_inclusion(&wire);
    says.included_height = PAID;
    let claims_11 = status_node(says);
    let (ok, out) = r.status(&[&claims_11]);
    assert!(ok && !out.contains("Paid") && out.contains("no record of this payment there") && out.contains("does not mean it was not included: do not pay again"), "{out}");
    assert!(out.contains("agc-wallet rescan --node HOST:PORT --from 11"), "{out}");
    assert!(r.outbox().len() == 1 && r.archive().is_empty(), "{out}");
    // What it names finds it.
    let (ok, out, err) = r.cli(&["rescan", "--node", &node, "--from", "11", "--network", "local"]);
    assert!(ok, "{out}{err}");
    let silent_on_it = status_node(Says { state: 0, included_height: 0, tip_height: DEEP_TIP, spent_by: 0, pending_is: 0, conflict_seen: false, evidence: None });
    let (ok, out) = r.status(&[&silent_on_it]);
    assert!(ok && out.contains(&format!("Paid: in block 11 of the chain your node ({node}) served and this wallet scanned, 1 block deep, resting on this wallet's scan alone: no node was asked")), "{out}");
    assert!(!out.contains("confirmed by your node"), "{out}");
    assert!(r.outbox().len() == 1 && r.archive().is_empty(), "one block deep is not archived: {out}");
    // M8: 1,440 deep, and the node asked names block 7 with evidence for a block of its own.
    {
        let mut s = Store::open(&r.path, "pw").unwrap();
        s.set_last_scanned_height(PAID + 1_440).unwrap();
        s.mark_tree_verified().unwrap();
    }
    // Story 22.11: the wallet's own record decides it and the node, which would have named block 7, is not asked.
    let (names_7, names_7_log) = status_node_counted(attack_forged_inclusion(&wire));
    let (ok, out) = r.status(&[&names_7]);
    assert!(ok && r.outbox().is_empty() && r.archive().len() == 1, "{out}");
    assert!(out.contains("No node was asked.") && !out.contains("names block 7"), "{out}");
    assert!(payment_requests(&names_7_log).is_empty(), "{:?}", names_7_log.lock().unwrap());
    let record: serde_json::Value = serde_json::from_str(&common::plain_record(&r.archive()[0].with_extension("json"))).unwrap();
    assert_eq!((record["scan"]["height"].as_u64(), record["scan"]["served_by"].as_str(), record["claims"].as_array().map(Vec::len)), (Some(PAID), Some(node.as_str()), Some(0)), "{record}");
    // M5: the record is forgotten, the node to read it again from does not answer.
    let (ok, out, err) = r.cli(&["rescan", "--node", "127.0.0.1:1", "--from", "11", "--network", "local"]);
    assert!(!ok, "{out}{err}");
    assert!(out.contains("was recorded as included in block 11") && out.contains("That record is undone") && out.contains("agc-wallet submit"), "{out}{err}");
    let (_, listed, _) = r.cli(&["list", "--network", "local"]);
    assert!(listed.contains("archived as included, block 11; this wallet's own scan has no record of that now, which does not mean it was not included"), "{listed}");
}

// ---- Story 18.4 (DR-6, DR-20): invented blocks above the tip, a scan cut short, a wrong leaf after 2,000 blocks ------------------------------------------------

/// A node that serves `real` (block `k` holds the note `real[k-1]`, at leaf `k`) and then `extra` more blocks that hold no leaf, so the note root at ITS tip is
/// still `root` (the real tree's). `wrong_leaf`: one of the extra blocks instead holds one leaf the chain does not have. `cut`: the node stops serving blocks
/// above this height although its tip is higher (a scan cut short).
struct Long {
    real: Vec<Note>,
    extra: u64,
    wrong_leaf: Option<u64>,
    root: Field,
    cut: Option<u64>,
}

fn long_node(l: Long) -> String {
    serve(long_handler(l))
}

fn long_handler(l: Long) -> Handler {
    let real = l.real.len() as u64;
    let total = real + l.extra;
    let mut h = Hasher::new().unwrap();
    let hashes: Vec<Field> = (0..=total).map(|k| if k == 0 { wallet::chain::genesis_id(agc_constants::Network::LocalNet) } else { h.sponge(&[from_u64(0xB10C), from_u64(k)]).unwrap() }).collect();
    // The leaf the chain does not hold is a note whose opening IS its commitment (Story 21.1 hashes every public opening), so only the root check can see it.
    let forged = Note::new(&mut h, [0x07; 32], 1, [1; 32], 0).unwrap();
    let handler: Handler = Arc::new(move |name: &str, bytes: &[u8]| {
        let limit = l.cut.unwrap_or(total);
        let first_of = |k: u64| if k <= real { k } else { real + 1 + u64::from(l.wrong_leaf.is_some_and(|w| k > w)) };
        let count_of = |k: u64| u32::from((k > 0 && k <= real) || l.wrong_leaf == Some(k));
        match name {
            "GetAgcPublicNotes" => {
                let r = PubReq::decode(bytes).unwrap();
                let blocks = (r.start..r.end.min(limit + 1))
                    .map(|k| {
                        // Block 0 lists no leaf and no note, as a real node's (Story 21.12: the downward walk of a reorganisation reaches it).
                        let notes = if k == 0 {
                            vec![]
                        } else if k <= real {
                            let note = &l.real[(k - 1) as usize];
                            vec![PubNote { leaf_index: k, pk: note.pk.to_vec(), amount: note.amount, r: note.r.to_vec(), stamp: note.stamp, commitment: note.commitment.to_vec(), tag_field: vec![0; 32] }]
                        } else if l.wrong_leaf == Some(k) {
                            vec![PubNote { leaf_index: first_of(k), pk: forged.pk.to_vec(), amount: forged.amount, r: forged.r.to_vec(), stamp: forged.stamp, commitment: forged.commitment.to_vec(), tag_field: vec![0; 32] }]
                        } else {
                            vec![]
                        };
                        PubBlock { height: k, hash: hashes[k as usize].to_vec(), prev_hash: if k == 0 { vec![0; 32] } else { hashes[k as usize - 1].to_vec() }, epoch: epoch_at(k), first_index: first_of(k), output_count: count_of(k), notes }
                    })
                    .collect();
                Ok(PubResp { tip_height: total, tip_hash: hashes[total as usize].to_vec(), max_range: 128, blocks, tip_note_root: l.root.to_vec() }.encode_to_vec())
            },
            "GetAgcEncryptedOutputs" => {
                let r = PubReq::decode(bytes).unwrap();
                let blocks: Vec<EncBlock> = (r.start..r.end.min(limit + 1)).map(|k| EncBlock { height: k, hash: hashes[k as usize].to_vec(), first_index: first_of(k), output_count: count_of(k), outputs: vec![], nullifiers: vec![] }).collect();
                let next = r.start + blocks.len() as u64;
                Ok(EncResp { tip_height: total, tip_hash: hashes[total as usize].to_vec(), max_range: 128, max_outputs: 1 << 20, blocks, next_height: next }.encode_to_vec())
            },
            other => Err(tonic::Status::unimplemented(format!("{other} is not served by this stub"))),
        }
    });
    handler
}

fn last_scanned(r: &Rig) -> u64 {
    Store::open(&r.path, "pw").unwrap().last_scanned_height()
}

/// ⭐ **I/O row C1, DR-6 (and C2 through the real binary): 2,000 invented blocks above the real tip strand a wallet; `rescan` recovers it.** A node serves the
/// real chain of 12 blocks and then 2,000 invented ones (no leaf, so the real note root still matches at the invented tip), and the wallet's whole recorded
/// window is above any honest tip. An honest node then cannot be scanned: the wallet changes nothing, says so and names `rescan`. `rescan` against the honest
/// node rebuilds the view and keeps the seed, the award key and the outbox. NEGATIVE CONTROL: a wallet that never saw the invented blocks scans the same
/// honest node with no complaint.
#[test]
fn two_thousand_invented_blocks_above_the_tip_strand_the_wallet_and_rescan_recovers_it() {
    let r = rig("stranded");
    let real = chain_with(|_| r.pk);
    let (root, notes) = (real.root, real.notes.clone());
    let liar = long_node(Long { real: notes.clone(), extra: 2_000, wrong_leaf: None, root, cut: None });
    let honest_node = long_node(Long { real: notes.clone(), extra: 0, wrong_leaf: None, root, cut: None });
    let (award_c, award_pk) = ([0xC1u8; 32], [0xA1u8; 32]);
    let entropy = {
        let mut s = Store::open(&r.path, "pw").unwrap();
        s.record_award(&award_c, &award_pk).unwrap();
        s.entropy().unwrap().to_vec()
    };
    let (ok, out, err) = r.cli(&["scan", "--node", &liar, "--network", "local"]);
    assert!(ok, "{out}{err}");
    assert_eq!((last_scanned(&r), unspent_count(&r)), (2_012, HEIGHT as usize), "the wallet took the invented blocks in");
    // Stranded: every recorded block is above the honest tip.
    let (ok, out, err) = r.cli(&["scan", "--node", &honest_node, "--network", "local"]);
    assert!(!ok, "{out}{err}");
    assert!(err.contains("below every block this wallet recorded") && err.contains("agc-wallet rescan") && err.contains("keeps your seed"), "it names the command: {err}");
    assert_eq!(last_scanned(&r), 2_012, "nothing was changed");
    // Negative control: a wallet that never saw the invented blocks.
    let fresh = rig("stranded-control");
    let (ok, out, err) = fresh.cli(&["scan", "--node", &honest_node, "--network", "local"]);
    assert!(ok, "{out}{err}");
    assert_eq!(last_scanned(&fresh), HEIGHT, "an honest node is scanned without complaint (its notes pay another wallet)");
    // The recovery.
    let (ok, out, err) = r.cli(&["rescan", "--node", &honest_node, "--network", "local"]);
    assert!(ok, "{out}{err}");
    assert!(out.contains("Forgot what was scanned from block 1 up") && out.contains("Kept: your seed, your award keys, your outbox"), "{out}");
    assert_eq!((last_scanned(&r), unspent_count(&r)), (HEIGHT, HEIGHT as usize), "rebuilt from the honest node");
    let s = Store::open(&r.path, "pw").unwrap();
    assert_eq!(s.entropy().unwrap().to_vec(), entropy, "the seed is kept");
    assert_eq!(s.awards().unwrap(), vec![(award_c, award_pk)], "the award key is kept");
    drop(s); // Story 18.5: one process holds a store at a time
    assert_eq!(r.outbox().len(), 1, "the outbox is kept");
    // `rescan --from N`: blocks below N survive, the printed start is N, and a start past the scanned height forgets nothing and says so.
    let (ok, out, err) = r.cli(&["rescan", "--node", &honest_node, "--from", "7", "--network", "local"]);
    assert!(ok, "{out}{err}");
    assert!(out.contains("Forgot what was scanned from block 7 up (6 note(s))"), "{out}");
    assert_eq!((last_scanned(&r), unspent_count(&r)), (HEIGHT, HEIGHT as usize), "rescanned to the tip again");
    let (ok, out, err) = r.cli(&["rescan", "--node", &honest_node, "--from", "50", "--network", "local"]);
    assert!(!ok && err.contains("Nothing was forgotten") && !out.contains("Forgot"), "{out}{err}");
    assert_eq!((last_scanned(&r), unspent_count(&r)), (HEIGHT, HEIGHT as usize), "nothing changed");
    // A node that dies after the forget: the wallet says what was forgotten and how to finish.
    let (ok, _, err) = r.cli(&["rescan", "--node", "127.0.0.1:1", "--from", "7", "--network", "local"]);
    assert!(!ok && err.contains("already forgotten") && err.contains("agc-wallet scan"), "{err}");
    assert_eq!(last_scanned(&r), 6, "blocks below 7 survive");
    assert_eq!(unspent_count(&r), 6);
    assert_eq!(r.outbox().len(), 1);
    // `--from` and the flag's misuse.
    let (ok, _, err) = r.cli(&["scan", "--node", &honest_node, "--from", "3", "--network", "local"]);
    assert!(!ok && err.contains("--from applies only to rescan"), "{err}");
}

/// **I/O row X1, DR-20: a scan cut short.** A node that stops serving blocks at 6 (its tip says 12) leaves a wallet that committed six blocks and trusts none
/// of their notes: none is counted, none is announced. The scan that resumes against a node that serves on counts and announces all of them.
#[test]
fn a_scan_cut_short_counts_and_announces_no_note_it_did_not_check() {
    let r = rig("cut-short");
    let real = chain_with(|_| r.pk);
    let (root, notes) = (real.root, real.notes.clone());
    let cut = long_node(Long { real: notes.clone(), extra: 0, wrong_leaf: None, root, cut: Some(6) });
    let (ok, out, err) = r.cli(&["scan", "--node", &cut, "--network", "local"]);
    assert!(!ok, "{out}{err}");
    assert!(!out.contains("Found a payment"), "nothing unchecked is announced: {out}");
    assert_eq!((last_scanned(&r), unspent_count(&r)), (6, 0), "six blocks committed, no note of them counted");
    let (_, listed, _) = r.cli(&["list", "--network", "local"]);
    assert!(!listed.contains("Total:"), "and none is in the balance: {listed}");
    // Resume.
    let whole = long_node(Long { real: notes, extra: 0, wrong_leaf: None, root, cut: None });
    let (ok, out, err) = r.cli(&["scan", "--node", &whole, "--network", "local"]);
    assert!(ok, "{out}{err}");
    assert_eq!(out.matches("Found a payment").count(), HEIGHT as usize, "all twelve are announced once the tree is checked: {out}");
    assert_eq!((last_scanned(&r), unspent_count(&r)), (HEIGHT, HEIGHT as usize));
}

/// ⭐ **I/O row L1, DR-20: a wrong leaf after 2,000 blocks goes back to the last checked root, not the genesis.** The wallet checked its tree at block 12; a
/// node then serves 2,100 blocks, one holding a leaf the chain does not have. The scan is refused by name and the wallet stands at block 12 with its twelve
/// notes, where it used to be wiped to the genesis. NEGATIVE CONTROL: the same 2,100 blocks without the wrong leaf scan to the end.
#[test]
fn a_wrong_leaf_after_two_thousand_blocks_goes_back_to_the_last_checked_root() {
    let r = rig("wrong-leaf");
    let real = chain_with(|_| r.pk);
    let (root, notes) = (real.root, real.notes.clone());
    let honest_node = long_node(Long { real: notes.clone(), extra: 0, wrong_leaf: None, root, cut: None });
    let (ok, out, err) = r.cli(&["scan", "--node", &honest_node, "--network", "local"]);
    assert!(ok, "{out}{err}");
    let lying = long_node(Long { real: notes.clone(), extra: 2_100, wrong_leaf: Some(HEIGHT + 1_050), root, cut: None });
    let (ok, out, err) = r.cli(&["scan", "--node", &lying, "--network", "local"]);
    assert!(!ok, "{out}{err}");
    assert!(err.contains("does not match the node's note root"), "{err}");
    assert!(!out.contains("Found a payment"), "{out}");
    assert_eq!((last_scanned(&r), unspent_count(&r)), (HEIGHT, HEIGHT as usize), "back to the last checked block, not to the genesis");
    // Negative control: the same length, nothing wrong.
    let fine = long_node(Long { real: notes, extra: 2_100, wrong_leaf: None, root, cut: None });
    let (ok, out, err) = r.cli(&["scan", "--node", &fine, "--network", "local"]);
    assert!(ok, "{out}{err}");
    assert_eq!((last_scanned(&r), unspent_count(&r)), (HEIGHT + 2_100, HEIGHT as usize));
}

// ---- wrong city data ----------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, PartialEq, prost::Message)]
struct TermResp {
    #[prost(uint64, tag = "1")]
    tip_height: u64,
    #[prost(uint32, tag = "2")]
    tip_epoch: u32,
    #[prost(uint32, tag = "3")]
    term: u32,
    #[prost(uint64, tag = "4")]
    next_boundary: u64,
    #[prost(uint64, tag = "5")]
    epochs_to_boundary: u64,
    #[prost(message, repeated, tag = "9")]
    removed: Vec<TermRemoved>,
}
#[derive(Clone, PartialEq, prost::Message)]
struct TermRemoved {
    #[prost(uint32, tag = "1")]
    city: u32,
    #[prost(uint32, tag = "2")]
    removed_epoch: u32,
}

/// Wrong city data: a node that reports the wallet's city REMOVED (it is not) is labelled as the node's claim, and the wallet builds and spends nothing on
/// it without the user (`send` refuses and the outbox is untouched). NEGATIVE CONTROL: the same command against a node that reports nothing says so, also as
/// the node's report, and goes on to its own next step.
#[test]
fn wrong_city_data_is_shown_as_the_nodes_report_and_nothing_is_spent_on_it() {
    let r = rig("city");
    let says = |removed: bool| {
        let handler: Handler = Arc::new(move |name: &str, _: &[u8]| match name {
            "GetAgcTerm" => Ok(TermResp {
                tip_height: 3_000,
                tip_epoch: 300,
                term: 1,
                next_boundary: 600,
                epochs_to_boundary: 300,
                // Story 21.5: the wallet asks with no city and reads the whole answer's removed list.
                removed: removed.then_some(TermRemoved { city: 6, removed_epoch: 300 }).into_iter().collect(),
            }
            .encode_to_vec()),
            other => Err(tonic::Status::unimplemented(format!("{other} is not served by this stub"))),
        });
        serve(handler)
    };
    let lie = says(true);
    let (_, out, _) = r.cli(&["city", "show", "--node", &lie]);
    assert!(out.contains(&format!("Your node ({lie}) reports")) && out.contains("removed city 6"), "labelled as the node's claim: {out}");
    let to = r.address_text();
    let (ok, out, err) = r.cli(&["send", "--to", &to, "--amount", "10", "--node", &lie, "--network", "local"]);
    assert!(!ok && err.contains(&format!("Your node ({lie}) reports")) && err.contains("Nothing was spent"), "{out}{err}");
    assert_eq!(r.outbox().len(), 1, "no new payment was built (only the one this test put there)");
    assert!(r.spent().is_empty());
    // Negative control: a node that reports nothing announced says so, still as its own report.
    let fine = says(false);
    let (_, out, _) = r.cli(&["city", "show", "--node", &fine]);
    assert!(out.contains(&format!("Your node ({fine}) reports no removal announced")), "{out}");
}

/// A plaintext second node beyond this machine is refused for `status` and `scan` before ANY connection (the loopback first node is never asked either),
/// and `--allow-plaintext` is passed through to the second node (with it, the refusal is gone and the second fails on its own terms).
#[test]
fn a_plaintext_second_node_is_refused_before_any_connection_and_the_flag_reaches_it() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let r = rig("plaintext-second");
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let handler: Handler = Arc::new(move |_: &str, _: &[u8]| {
        seen.fetch_add(1, Ordering::SeqCst);
        Err(tonic::Status::unimplemented("counting stub"))
    });
    let first = serve(handler);
    for cmd in ["status", "scan"] {
        let (ok, out, err) = r.cli(&[cmd, "--node", &first, "--second-node", "10.0.0.5:1", "--network", "local"]);
        let text = format!("{out}{err}");
        assert!(!ok && text.contains("unencrypted beyond this machine") && text.contains("--allow-plaintext"), "{cmd}: {text}");
        assert_eq!(calls.load(Ordering::SeqCst), 0, "{cmd}: nothing was asked of either node");
    }
    // With the flag the second node is accepted as an address (this name does not resolve, so it fails on its own terms, not on plaintext).
    for cmd in ["status", "scan"] {
        let (_, out, err) = r.cli(&[cmd, "--node", &first, "--second-node", "example.invalid:1", "--allow-plaintext", "--network", "local"]);
        assert!(!format!("{out}{err}").contains("unencrypted beyond this machine"), "{cmd}: {out}{err}");
    }
    assert_undecided(&r, "plaintext second");
}

/// What a node that holds the payment in its pool says (state PENDING, nothing in a block), with `pending_is` and `conflict_seen` as the test chooses.
fn pending_says(pending_is: i32, conflict_seen: bool) -> Says {
    Says { state: 1, included_height: 0, tip_height: DEEP_TIP, spent_by: 0, pending_is, conflict_seen, evidence: None }
}

/// ⭐ **Story 16.22: the "seen by the network" state, and a node that lies about it.** A node says PENDING and that its pool holds THIS payment: the wallet
/// says "seen by your node", names the node and calls it that node's word; it never says a word of confirmation, archives nothing and records no spent
/// note, because a node can claim "seen" for a payment it does not hold. Negative controls: an older node (no new fields) is "reports it pending"
/// without "seen", a node that holds another payment is never "seen", a conflict is a warning, and two nodes that both say it are "your two nodes".
#[test]
fn a_node_that_claims_seen_is_shown_as_that_nodes_claim_and_never_as_a_confirmation() {
    let r = rig("pool22");
    let lies = status_node(pending_says(1, false));
    let (ok, out) = r.status(&[&lies]);
    assert!(ok, "{out}");
    assert!(out.contains(&format!("Seen by your node ({lies}), not yet in a block.")) && out.contains("its word"), "{out}");
    let lower = out.to_lowercase();
    for w in ["confirmed", "paid", concat!("fi", "nal"), "received"] {
        assert!(!lower.contains(w), "{w:?} in {out}");
    }
    assert_undecided(&r, &out);

    // An older node: PENDING and no new fields.
    let older = status_node(pending_says(0, false));
    let (_, out) = r.status(&[&older]);
    assert!(out.contains(&format!("Your node ({older}) reports it pending")) && !out.to_lowercase().contains("seen"), "{out}");
    assert_undecided(&r, &out);

    // A node whose pool holds a different payment of the coin.
    let other = status_node(pending_says(2, false));
    let (_, out) = r.status(&[&other]);
    assert!(out.contains(&format!("Your node ({other}) holds a different payment of this coin")) && !out.to_lowercase().contains("seen"), "{out}");
    assert_undecided(&r, &out);

    // A conflict that was seen is a warning.
    let conflict = status_node(pending_says(1, true));
    let (_, out) = r.status(&[&conflict]);
    assert!(out.contains("Warning: a different payment of the same coin was also seen; until a block holds yours, either can be mined."), "{out}");
    assert_undecided(&r, &out);

    // Story 22.11: a second node that would say it too is asked nothing, so it is never "your two nodes", and what it would say is not said.
    let (b, b_log) = status_node_counted(pending_says(1, false));
    let (_, out) = r.status(&[&lies, &b]);
    assert!(out.contains(&format!("Seen by your node ({lies}), not yet in a block.")) && !out.contains("Seen by your two nodes"), "{out}");
    assert!(out.contains(&format!("Your second node ({b}) was not asked about any payment")), "{out}");
    assert_undecided(&r, &out);
    // A second node whose pool holds another payment: not said either.
    let (_, out) = r.status(&[&lies, &other]);
    assert!(out.contains(&format!("Seen by your node ({lies})")) && !out.contains("Seen by your two nodes") && !out.contains("holds a different payment"), "{out}");
    assert_undecided(&r, &out);
    assert!(b_log.lock().unwrap().is_empty(), "the second node was asked something");
}

// ---- Story 18.1 (EA-4, DR-18): a scheme the wallet cannot honour, and a node's text on the terminal -----------------------------------------------------

/// S1/S2: `https://` (any case) and every other scheme is refused BY NAME before any connection, even with `--allow-plaintext`; S3 is the negative control:
/// the same stub, reached through `http://` and a bare `host:port`, is asked.
#[test]
fn a_scheme_other_than_http_is_refused_by_name_before_any_connection() {
    let r = rig("scheme");
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let a2 = asked.clone();
    let node = serve(Arc::new(move |_, _| {
        a2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Err(tonic::Status::unavailable("stub"))
    }));
    for scheme in ["https", "HTTPS", "ftp"] {
        for extra in [vec![], vec!["--allow-plaintext"]] {
            for cmd in ["status", "scan", "submit"] {
                let url = format!("{scheme}://{node}");
                let mut args = if cmd == "submit" { vec![cmd, "x", "--node", url.as_str()] } else { vec![cmd, "--node", url.as_str(), "--network", "local"] };
                args.extend(extra.iter().copied());
                let (ok, out, err) = r.cli(&args);
                let all = format!("{out}{err}");
                assert!(!ok && all.contains("is not supported: this wallet has no TLS"), "{args:?}: {all}");
            }
        }
    }
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 0, "no request reached the node");
    // negative control: the wallet does talk to this stub through http:// and through no scheme at all
    for url in [format!("http://{node}"), node.clone()] {
        let (_, out, err) = r.cli(&["status", "--node", &url, "--network", "local"]);
        assert!(!format!("{out}{err}").contains("no TLS"), "{url}: {out}{err}");
    }
    assert!(asked.load(std::sync::atomic::Ordering::SeqCst) > 0, "the control did reach the node");
}

/// E1/E2: a node's error text carrying escape bytes is printed inert (visible codes, no control byte); E3: an honest reason with non-ASCII letters is unchanged.
#[test]
fn text_from_a_node_is_escaped_before_it_reaches_the_terminal() {
    // the helper, on a table of control bytes
    for b in (0u8..0x20).chain([0x7f]) {
        let s = wallet::words::inert(&format!("a{}b", b as char));
        assert_eq!(s, format!("a\\x{b:02x}b"));
    }
    for c in 0x80u32..=0x9f {
        let s = wallet::words::inert(&format!("a{}b", char::from_u32(c).unwrap()));
        assert_eq!(s, format!("a\\u{{{c:x}}}b"));
    }
    assert_eq!(wallet::words::inert("Zürich \u{e9}\u{4e2d} fine: 1 < 2"), "Zürich \u{e9}\u{4e2d} fine: 1 < 2");

    let hostile = "bad \x1b[2J\x1b]0;x\x07 \u{9b}31m end";
    for code in [tonic::Code::InvalidArgument, tonic::Code::Unavailable] {
        let r = rig("escape");
        let node = serve(Arc::new(move |_, _| Err(tonic::Status::new(code, hostile))));
        let (_, out, err) = r.cli(&["status", "--node", &node, "--network", "local"]);
        let all = format!("{out}{err}");
        assert!(all.contains("\\x1b[2J\\x1b]0;x\\x07") && all.contains("\\u{9b}31m"), "{code:?}: {all:?}");
        assert!(!all.chars().any(|c| c.is_control() && c != '\n' && c != '\t'), "{code:?}: a control character reached the output: {all:?}");
    }
    // negative control: an honest reason passes through unchanged
    let r = rig("escape-honest");
    let node = serve(Arc::new(|_, _| Err(tonic::Status::invalid_argument("Zürich ist gesperrt"))));
    let (_, out, err) = r.cli(&["status", "--node", &node, "--network", "local"]);
    assert!(format!("{out}{err}").contains("Zürich ist gesperrt"), "{out}{err}");
}

// ---- Story 21.3 (D-835, findings T11 and T12): the offer path and "Paid" read who spent the note -------------------------------------------------

/// [`status_node`] that also counts what it was asked. It serves no `SubmitAgcPayment`: a submit shows in the count and fails the command.
fn counted_status_node(says: Says) -> (String, Arc<Mutex<Vec<String>>>) {
    let log: Arc<Mutex<Vec<String>>> = Default::default();
    let seen = log.clone();
    let handler: Handler = Arc::new(move |name: &str, _: &[u8]| {
        seen.lock().unwrap().push(name.to_string());
        match name {
            "GetAgcPaymentStatus" => {
                Ok(StatusResp { state: says.state, included_height: says.included_height, tip_height: says.tip_height, safe_depth: 1_440, spent_by: says.spent_by, pending_is: says.pending_is, conflict_seen: says.conflict_seen, ..Default::default() }.encode_to_vec())
            },
            other => Err(tonic::Status::unimplemented(format!("{other} is not served by this stub"))),
        }
    });
    (serve(handler), log)
}

/// ⭐ **T11:** `submit` asks the node where the payment is. A node that did not say THESE bytes are pending, or spent the note, is never said to hold this
/// payment: a different payment, pending or mined, is its own sentence, and so is no word on which. Nothing is submitted, the file is untouched, and the
/// unanswered marker stays. Controls: a node that says these bytes gets the old sentences and settles the marker.
#[test]
fn an_offer_of_a_payment_another_payment_spent_never_says_already_holds_this_payment() {
    let r = rig("offer213");
    let file = r.outbox().remove(0);
    let marker = file.with_extension("unanswered");
    let mined = |spent_by: i32| {
        let mut s = attack_forged_inclusion(&r.wire);
        s.spent_by = spent_by;
        s
    };
    let not_this: [(&str, Says, &str); 6] = [
        ("mined, another payment", mined(2), "says a different payment of this coin was mined, in block 7, not this one"),
        ("pending, another payment", pending_says(2, false), "holds a different payment of this coin, not this one, pending a block"),
        ("mined, not asked", mined(0), "says this coin was spent in block 7, and did not say whether by this payment"),
        ("mined, unknown", mined(3), "says this coin was spent in block 7, and did not say whether by this payment"),
        ("pending, not said", pending_says(0, false), "reports a payment of this coin pending a block, and did not say whether it is this one"),
        ("pending as this, spent by another", Says { spent_by: 2, ..pending_says(1, false) }, "holds a different payment of this coin, not this one, pending a block"),
    ];
    for (what, says, sentence) in not_this {
        std::fs::write(&marker, b"offered, no answer\n").unwrap();
        let (node, log) = counted_status_node(says);
        let (ok, out, err) = r.cli(&["submit", file.to_str().unwrap(), "--node", &node]);
        let all = format!("{out}{err}");
        assert!(!all.contains("holds this payment"), "{what}: the node did not say it holds these bytes: {all}");
        assert!(ok && all.contains(sentence), "{what}: {all}");
        assert!(all.contains("does not settle this payment"), "{what}: {all}");
        assert_eq!(*log.lock().unwrap(), vec!["GetAgcPaymentStatus"], "{what}: asked, nothing submitted");
        assert!(marker.is_file(), "{what}: the offer stays unresolved");
        assert_eq!(common::plain_payment(&file), r.wire, "{what}: the file is untouched");
    }
    // An attribution this wallet does not know is a protocol error, never read as "this": nothing is submitted and the marker stays.
    for (what, says) in [("spent_by 9", mined(9)), ("pending_is 9", pending_says(9, false))] {
        std::fs::write(&marker, b"offered, no answer\n").unwrap();
        let (node, log) = counted_status_node(says);
        let (ok, out, err) = r.cli(&["submit", file.to_str().unwrap(), "--node", &node]);
        let all = format!("{out}{err}");
        assert!(!ok && all.contains("broke the protocol") && !all.contains("holds this payment"), "{what}: {all}");
        assert_eq!(*log.lock().unwrap(), vec!["GetAgcPaymentStatus"], "{what}");
        assert!(marker.is_file(), "{what}");
    }
    // Honest controls: these bytes, in a block and pending.
    for (says, sentence) in [(mined(1), "says its chain already holds this payment, in block 7"), (pending_says(1, false), "already holds this payment, pending a block")] {
        std::fs::write(&marker, b"offered, no answer\n").unwrap();
        let (node, log) = counted_status_node(says);
        let (ok, out, err) = r.cli(&["submit", file.to_str().unwrap(), "--node", &node]);
        assert!(ok && out.contains(sentence) && out.contains("Nothing was offered again") && !out.contains("does not settle"), "{out}{err}");
        assert_eq!(*log.lock().unwrap(), vec!["GetAgcPaymentStatus"]);
        assert!(!marker.exists(), "an answer about these bytes settles the offer");
        assert!(file.is_file());
    }
}

/// ⭐ **T12:** "Paid:" is printed only for a claim that says THESE bytes spent the note. A block the node does not attribute (not asked, unknown), at any
/// depth, gets what the node said and no more; with two nodes, the one that does not attribute is never worded as having this payment. Control: the same
/// block, attributed, is "Paid".
#[test]
fn a_block_the_node_cannot_attribute_never_prints_paid() {
    let r = rig("unattributed213");
    scanned_up_to(&r, DEEP_TIP);
    let says = |spent_by: i32, tip_height: u64| {
        let mut s = attack_forged_inclusion(&r.wire);
        s.spent_by = spent_by;
        s.tip_height = tip_height;
        s
    };
    for spent_by in [0, 3] {
        for tip in [INCLUDED_AT, INCLUDED_AT + 3, DEEP_TIP] {
            let node = status_node(says(spent_by, tip));
            let (ok, out) = r.status(&[&node]);
            assert!(ok, "{out}");
            assert!(!out.contains("Paid"), "spent_by {spent_by}, tip {tip}: {out}");
            assert!(out.contains(&format!("Your node ({node}) says this coin was spent in block 7")) && out.contains("did not say whether by this payment"), "{out}");
            assert!(!out.contains("has this payment") && !out.contains("Confirmed by"), "{out}");
            assert_undecided(&r, &out);
        }
    }
    // Two nodes, the first does not attribute: it decides nothing, and (Story 22.11) the second is asked nothing, so it cannot make it "Paid".
    let (silent, mine) = (status_node(says(0, DEEP_TIP)), status_node(says(1, DEEP_TIP)));
    let (_, out) = r.status(&[&silent, &mine]);
    assert!(!out.contains("Paid") && out.contains("did not say whether by this payment"), "{out}");
    assert_undecided(&r, &out);
    // The first says this payment, deep; whatever the second node WOULD say (it does not attribute, deep or shallow; says another payment; holds another
    // payment pending; reports a payment pending and does not say which; says "this one" pending AND that another spent the coin) is not said, because it is not
    // asked: never "Paid", never "it holds the payment".
    let would_say = [
        says(0, DEEP_TIP),
        says(3, 100),
        says(2, 100),
        pending_says(2, false),
        pending_says(0, false),
        Says { spent_by: 2, ..pending_says(1, false) },
    ];
    for second_says in would_say {
        let (second, second_log) = status_node_counted(second_says);
        let (_, out) = r.status(&[&mine, &second]);
        assert!(!out.contains("Paid") && !out.contains("Confirmed by") && !out.contains("it has the payment") && !out.contains("it holds the payment"), "{out}");
        assert!(!out.contains("it says this coin was spent") && !out.contains("it holds a different payment") && !out.contains("it reports it pending"), "{out}");
        assert!(out.contains(&format!("Your second node ({second}) was not asked about any payment")), "{out}");
        assert!(second_log.lock().unwrap().is_empty(), "the second node was asked something: {:?}", second_log.lock().unwrap());
        assert_undecided(&r, &out);
    }
    // One node, pending and "another spent the coin": no block is named, so nothing is said to be mined.
    let node = status_node(Says { spent_by: 2, ..pending_says(1, false) });
    let (_, out) = r.status(&[&node]);
    assert!(out.contains("holds a different payment of this coin, not this one, pending a block") && !out.contains("was mined") && !out.contains("Paid"), "{out}");
    assert_undecided(&r, &out);
    // The same shallow block, attributed to these bytes: since Story 21.9 a node's word is not "Paid" either.
    let node = status_node(says(1, INCLUDED_AT + 3));
    let (ok, out) = r.status(&[&node]);
    assert!(ok && !out.contains("Paid") && out.contains("has this payment in block 7"), "{out}");
    assert_undecided(&r, &out);
    // Honest control: the wallet's own record of the payment in that block.
    scan_saw_payment(&r, INCLUDED_AT, its_block(&r.wire), INCLUDED_AT + 3);
    let (ok, out) = r.status(&[&node]);
    assert!(ok && out.contains("Paid: in block 7 of the chain your node served and this wallet scanned, 3 blocks deep, resting on this wallet's scan alone: no node was asked"), "{out}");
    assert_held_over_a_scanned_spend(&r, &out);
}

// ---- Story 21.4 (D-835, finding T14): the depth is counted to the wallet's own scanned tip ------------------------------------------------------

/// ⭐ **I/O rows D1, D2, D3 and D6.** The node says the payment is in block 7 and its tip is block 1,600 (or the largest number there is). The wallet counts
/// the depth to the LOWER of that and the block it has itself scanned to: nothing is archived and no note is marked spent on the node's tip alone, "Paid:"
/// never carries a depth the wallet did not see, and a wallet that has not scanned past block 7 says it has not seen the depth. NEGATIVE CONTROL: a wallet
/// that has scanned 1,440 blocks past block 7 archives the same answer.
#[test]
fn a_tip_far_above_the_wallets_scanned_tip_is_not_taken_as_depth() {
    // D2: the wallet's scanned tip is at or below the payment's block.
    for scanned in [0, INCLUDED_AT - 1, INCLUDED_AT] {
        for node_tip in [DEEP_TIP, u64::MAX] {
            let r = rig(&format!("214-unseen-{scanned}-{}", node_tip == u64::MAX));
            scanned_up_to(&r, scanned);
            let mut says = attack_forged_inclusion(&r.wire);
            says.tip_height = node_tip;
            let (ok, out) = r.status(&[&status_node(says)]);
            assert!(ok, "{out}");
            assert_undecided(&r, &out);
            assert!(!out.contains("Paid") && !out.contains("Confirmed by") && !out.contains("blocks deep, "), "no depth the wallet did not see: {out}");
            assert!(out.contains("depth not seen by this wallet"), "{out}");
            assert!(out.contains(&format!("This wallet has scanned only to block {scanned}, not past block 7")) && out.contains("agc-wallet scan"), "{out}");
        }
    }
    // D1: the wallet has scanned past block 7, but not 1,440 blocks past it. The depth it says is its own, and it says so.
    for (scanned, deep) in [(INCLUDED_AT + 1, "1 block deep"), (INCLUDED_AT + 3, "3 blocks deep"), (INCLUDED_AT + 1_439, "1439 blocks deep")] {
        let r = rig(&format!("214-short-{scanned}"));
        scanned_up_to(&r, scanned);
        let mut says = attack_forged_inclusion(&r.wire);
        says.tip_height = u64::MAX;
        let node = status_node(says);
        // Story 21.9: the node's word alone is never "Paid"; its depth is still counted to the wallet's tip, and said so.
        let (ok, out) = r.status(&[&node]);
        assert!(ok && !out.contains("Paid") && out.contains(&format!("has this payment in block 7, {deep}")), "{out}");
        assert!(out.contains(&format!("The depth rests on this wallet's scanned tip, block {scanned}")), "{out}");
        assert_undecided(&r, &out);
        // The wallet's own record of the payment in its block 7, which is not the block the node's evidence names.
        scan_saw_payment(&r, INCLUDED_AT, [7; 32], scanned);
        let (ok, out) = r.status(&[&node]);
        assert!(ok, "{out}");
        assert_held_over_a_scanned_spend(&r, &out);
        // Story 22.11: the record decides and holds it with no node asked, so what the node would say of another hash is not asked and not said.
        assert!(out.contains(&format!("Paid: in block 7 of the chain your node served and this wallet scanned, {deep}, resting on this wallet's scan alone: no node was asked; a reorganisation can still undo it until it is 1440 blocks deep;")), "{out}");
        assert!(!out.contains("confirmed by your node"), "no node confirmed anything: {out}");
        assert!(out.contains(&format!("the depth rests on this wallet's scanned tip, block {scanned}")) && !out.contains("Confirmed by"), "{out}");
        assert!(out.contains("No node was asked.") && !out.contains("which is not the block this wallet scanned at height 7"), "{out}");
    }
    // D6: two nodes that would agree, both far above the wallet's scanned tip. Story 22.11: neither is asked about the payment, so no "two nodes" is counted.
    let r = rig("214-two");
    scan_saw_payment(&r, INCLUDED_AT, its_block(&r.wire), INCLUDED_AT + 3);
    let (a, b) = (status_node(attack_forged_inclusion(&r.wire)), status_node(attack_forged_inclusion(&r.wire)));
    let (_, out) = r.status(&[&a, &b]);
    assert_held_over_a_scanned_spend(&r, &out);
    assert!(!out.contains("Confirmed by two nodes") && !out.contains("1593 blocks deep"), "{out}");
    assert!(out.contains("Paid: in block 7 of the chain your node served and this wallet scanned, 3 blocks deep, resting on this wallet's scan alone: no node was asked;") && !out.contains("confirmed by two nodes"), "no second node is counted: {out}");
    assert!(out.contains("3 blocks deep") && out.contains("the depth rests on this wallet's scanned tip, block 10"), "{out}");
    // A "superseded" over the wallet's own block 7, and the wallet only 3 blocks past it: no mark, nothing archived.
    let r = rig("214-superseded");
    let mut lie = attack_forged_inclusion(&r.wire);
    lie.spent_by = 2;
    lie.evidence.as_mut().unwrap().listed = Listed::NotInBlock;
    scanned_to(&r, INCLUDED_AT, lie.evidence.as_ref().unwrap().block_hash);
    scanned_up_to(&r, INCLUDED_AT + 3);
    let (_, out) = r.status(&[&status_node(lie)]);
    assert_undecided(&r, &out);
    assert!(out.contains("says a different payment of this coin was mined (in block 7, 3 blocks deep)") && !out.contains("1593 blocks deep") && !out.contains("Paid"), "{out}");
    assert!(out.contains("The depth rests on this wallet's scanned tip, block 10."), "{out}");
    // D3, the control: exactly 1,440 blocks by the wallet's own tip.
    let r = rig("214-deep");
    scan_saw_payment(&r, INCLUDED_AT, its_block(&r.wire), INCLUDED_AT + 1_440);
    let (ok, out) = r.status(&[&status_node(attack_forged_inclusion(&r.wire))]);
    assert!(ok && r.outbox().is_empty() && r.archive().len() == 1 && r.spent() == vec![hex(&r.nullifier)], "{out}");
    assert!(out.contains("Included: this payment is in block 7") && out.contains("Paid: in block 7 of the chain your node served and this wallet scanned, 1440 blocks deep, resting on this wallet's scan alone: no node was asked; the depth rests on this wallet's scanned tip, block 1447"), "{out}");
    assert!(out.contains("The depth rests on this wallet's scanned tip, block 1447."), "the archive line itself says whose tip: {out}");
    let record: serde_json::Value = serde_json::from_str(&common::plain_record(&r.archive()[0].with_extension("json"))).unwrap();
    assert_eq!(record["claims"].as_array().map(Vec::len), Some(0), "no node was asked, so none is kept: {record}");
    // The node's tip is the lower of the two. Story 21.9: the depth of the wallet's record is counted to the wallet's own tip, whatever the node's.
    let r = rig("214-node-lower");
    scan_saw_payment(&r, INCLUDED_AT, its_block(&r.wire), 3_000);
    let node = status_node(attack_forged_inclusion(&r.wire));
    let (ok, out) = r.status(&[&node]);
    assert!(ok && r.archive().len() == 1, "{out}");
    assert!(out.contains("2993 blocks deep") && out.contains("the depth rests on this wallet's scanned tip, block 3000") && !out.contains("node's tip"), "{out}");
}

// ---- Story 18.2 (EA-5, DR-16, DR-17): a payment as the chain holds it -----------------------------------------------------------------------------------

/// P1/P3: a node that says a block holds a DIFFERENT payment of this payment's note, however shallow, never gets a "Paid" line out of the wallet.
/// Negative control: the same shallow block, held by THIS payment, does.
#[test]
fn a_payment_another_payment_spent_is_never_paid() {
    let shallow_tip = INCLUDED_AT + 3;
    let r = rig("other-shallow");
    scanned_up_to(&r, DEEP_TIP);
    let mut lie = attack_forged_inclusion(&r.wire);
    lie.spent_by = 2;
    lie.tip_height = shallow_tip;
    let node = status_node(lie);
    let (ok, out) = r.status(&[&node]);
    assert!(ok, "{out}");
    assert!(out.contains("says a different payment of this coin was mined") && out.contains("3 blocks deep"), "{out}");
    assert!(!out.contains("Paid") && !out.contains("Confirmed by") && !out.contains("has this payment"), "a payment another one spent is never paid: {out}");
    assert_undecided(&r, &out);

    // P2: the pool of the node holds a different payment of the coin: never "seen", never paid (see also the 16.22 test above).
    let r2 = rig("other-pending");
    let node = status_node(pending_says(2, false));
    let (_, out) = r2.status(&[&node]);
    assert!(out.contains("holds a different payment of this coin, not this one") && !out.contains("Paid"), "{out}");

    // Two nodes, both deep, the first says this payment and the SECOND would say a different payment was mined: never "Paid", never archived. Story 22.11: the
    // second node is asked nothing, so it is not even said.
    let r4 = rig("other-second-only");
    // Story 21.19: the scan has seen the spend, so only the two nodes' disagreement can hold the payment.
    scan_saw_spend(&r4, INCLUDED_AT, [7; 32]);
    scanned_up_to(&r4, DEEP_TIP);
    let n1 = status_node(attack_forged_inclusion(&r4.wire));
    let mut other = attack_forged_inclusion(&r4.wire);
    other.spent_by = 2;
    let n2 = status_node(other);
    let (_, out) = r4.status(&[&n1, &n2]);
    assert!(!out.contains("Paid") && !out.contains("Confirmed by") && !out.contains("Your nodes disagree") && out.contains("was not asked about any payment"), "{out}");
    assert_held_over_a_scanned_spend(&r4, &out);

    // Negative control: this payment's own block, equally shallow, is "Paid" with its depth and the reorganisation caveat.
    let r3 = rig("this-shallow");
    scan_saw_payment(&r3, INCLUDED_AT, its_block(&r3.wire), shallow_tip);
    let mut mine = attack_forged_inclusion(&r3.wire);
    mine.tip_height = shallow_tip;
    let node = status_node(mine);
    let (ok, out) = r3.status(&[&node]);
    assert!(ok && out.contains("Paid: in block") && out.contains("3 blocks deep") && out.contains("a reorganisation can still undo it"), "{out}");
}

/// B1: a note a payment in the outbox spends is not in the balance and the change is said to be pending. Negative control: with no payment in the outbox the
/// same note is counted.
#[test]
fn list_leaves_out_a_note_whose_spend_is_pending_or_mined() {
    let d = std::env::temp_dir().join(format!("agc-hostile-{}-list-pending", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let path = d.join("w.agcw");
    let mut h = Hasher::new().unwrap();
    let (entropy, keys) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    let note = {
        let mut s = Store::create(&path, "pw", Kdf::TESTING, &entropy, agc_constants::Network::MainNet, keys.address(), true).unwrap();
        let n = Note::new(&mut h, keys.address().pk, 5 * COIN, from_u64(77), 0).unwrap();
        s.add_note(&n, 0).unwrap();
        s.set_last_scanned_height(10).unwrap();
        n
    };
    let r = Rig { path: path.clone(), wire: vec![], nullifier: [0; 32], pk: keys.address().pk };
    let (ok, out, err) = r.cli(&["list"]);
    assert!(ok, "{err}");
    assert!(out.contains("Total: 5.000000000 AGC") && !out.contains("Not counted above"), "control: with nothing in the outbox the note is counted: {out}");

    let mut wire = vec![0x11u8; wallet::send::wire_size()];
    wire[32..64].copy_from_slice(&note.nullifier(&mut h, keys.spend_key()).unwrap());
    let outbox = d.join("outbox");
    std::fs::create_dir_all(&outbox).unwrap();
    std::fs::write(wallet::route::outbox_file(&outbox, &wire), &wire).unwrap();
    let (ok, out, err) = r.cli(&["list"]);
    assert!(ok, "{err}");
    assert!(out.contains("No coins yet.") && !out.contains("Total:"), "the spent-in-flight note is not in the balance: {out}");
    assert!(out.contains("Not counted above") && out.contains("change is pending"), "{out}");
}

impl Rig {
    /// `cli` with more lines on standard input after the passphrase (a typed confirmation).
    fn cli_lines(&self, args: &[&str], lines: &str) -> (bool, String) {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let mut c = Command::new(env!("CARGO_BIN_EXE_agc-wallet"))
            .args(["--wallet", self.path.to_str().unwrap(), "--passphrase-stdin"])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = c.stdin.take().unwrap().write_all(format!("pw\n{lines}").as_bytes());
        let o = c.wait_with_output().unwrap();
        (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
    }
}

/// ⭐ **Story 18.5 (DR-8): a node that pools the payment and never mines it.** `status` keeps the payment in the outbox however long the node says "pending"
/// (it holds its note), and `abandon` is the user's way out: it WARNS that the old bytes may still be mined, does nothing without the typed confirmation, and
/// then moves the file to `outbox/abandoned/` (kept, never deleted) and clears the `.unanswered` marker, so the note is spendable again. The wallet lets a
/// payment go by itself only once its own scan has passed the root window (Story 21.10); `abandon` is the user's own word, so it always warns.
#[test]
fn abandon_before_the_window_warns_the_old_bytes_may_still_be_mined() {
    let r = rig("abandon185");
    let pooled = status_node(pending_says(1, false));
    let (ok, out) = r.status(&[&pooled]);
    assert!(ok, "{out}");
    assert_undecided(&r, &out);
    let file = r.outbox().remove(0);
    let marker = file.with_extension("unanswered");
    std::fs::write(&marker, b"offered, no answer\n").unwrap();

    // Not confirmed: nothing moves.
    let (ok, out) = r.cli_lines(&["abandon", file.to_str().unwrap()], "no\n");
    assert!(!ok, "{out}");
    assert!(out.contains("may still be mined"), "the warning: {out}");
    assert!(file.is_file() && marker.is_file(), "an unconfirmed abandon changes nothing: {out}");

    // Confirmed: the file is kept aside, the marker goes, the outbox no longer pins the note.
    let (ok, out) = r.cli_lines(&["abandon", file.to_str().unwrap()], "abandon\n");
    assert!(ok, "{out}");
    assert!(out.contains("may still be mined") && out.contains("Let go"), "{out}");
    assert!(r.outbox().is_empty() && !marker.exists(), "{out}");
    let kept = files_in(&r.dir().join("outbox").join("abandoned"), "agcpay");
    assert_eq!(kept.len(), 1, "the bytes are kept, never deleted");
    assert_eq!(common::plain_payment(&kept[0]), r.wire);
    assert!(wallet::route::pending_nullifiers(&r.dir().join("outbox"), None).unwrap().is_empty(), "the note is no longer pinned");

    // A second payment with the same file name is kept beside the first, never over it.
    let again = r.dir().join("outbox").join(file.file_name().unwrap());
    std::fs::write(&again, b"another payment, same name").unwrap();
    let (ok, out) = r.cli_lines(&["abandon", again.to_str().unwrap()], "abandon\n");
    assert!(ok, "{out}");
    assert_eq!(std::fs::read_dir(r.dir().join("outbox").join("abandoned")).unwrap().count(), 2, "both kept");
    assert_eq!(common::plain_payment(&kept[0]), r.wire, "the first was not overwritten");

    // A failed move says so, keeps the file and its marker, and does not claim the note is free. A regular FILE where the `abandoned` directory
    // belongs makes the move fail for every user, root included.
    let stuck = r.dir().join("outbox").join("stuck.agcpay");
    std::fs::write(&stuck, b"x").unwrap();
    let stuck_marker = stuck.with_extension("unanswered");
    std::fs::write(&stuck_marker, b"offered\n").unwrap();
    let ab = r.dir().join("outbox").join("abandoned");
    let ab_saved = r.dir().join("outbox-abandoned-saved");
    std::fs::rename(&ab, &ab_saved).unwrap();
    std::fs::write(&ab, b"not a directory").unwrap();
    let (ok, out) = r.cli_lines(&["abandon", stuck.to_str().unwrap()], "abandon\n");
    std::fs::remove_file(&ab).unwrap();
    std::fs::rename(&ab_saved, &ab).unwrap();
    assert!(!ok && out.contains("could not be moved aside") && !out.contains("Let go") && stuck.is_file() && stuck_marker.is_file(), "{out}");
    std::fs::remove_file(&stuck).unwrap();
    std::fs::remove_file(&stuck_marker).unwrap();

    // The suffixed name keeps its extension, so the kept file is still found by it.
    assert!(ab.join(format!("{}.1.agcpay", file.file_stem().unwrap().to_string_lossy())).is_file(), "a name taken gets x.1.agcpay, not x.agcpay.1");

    // A bare file name, run from inside the outbox, is let go like a full path (the relative path has no parent component).
    let bare = r.dir().join("outbox").join("bare.agcpay");
    std::fs::write(&bare, b"b").unwrap();
    let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_agc-wallet"))
        .current_dir(r.dir().join("outbox"))
        .args(["--wallet", r.path.to_str().unwrap(), "--passphrase-stdin", "abandon", "bare.agcpay"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut c.stdin.take().unwrap(), b"pw\nabandon\n").unwrap();
    let o = c.wait_with_output().unwrap();
    assert!(o.status.success() && !bare.exists() && ab.join("bare.agcpay").is_file(), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));

    // Only a `.agcpay` file in THIS wallet's outbox is let go: a payment in another directory named `outbox`, and a non-payment in the real one, are refused.
    let other = r.dir().join("other").join("outbox");
    std::fs::create_dir_all(&other).unwrap();
    let foreign = other.join("f.agcpay");
    std::fs::write(&foreign, b"y").unwrap();
    let (ok, out) = r.cli_lines(&["abandon", foreign.to_str().unwrap()], "abandon\n");
    assert!(!ok && out.contains("not in an outbox/ directory beside this wallet") && foreign.is_file(), "{out}");
    let text = r.dir().join("outbox").join("note.txt");
    std::fs::write(&text, b"z").unwrap();
    let (ok, out) = r.cli_lines(&["abandon", text.to_str().unwrap()], "abandon\n");
    assert!(!ok && out.contains("not a payment waiting in the outbox") && text.is_file(), "{out}");
    std::fs::remove_file(&text).unwrap();

    // A held store refuses abandon before anything moves.
    let held = r.dir().join("outbox").join("held.agcpay");
    std::fs::write(&held, b"w").unwrap();
    let guard = Store::open(&r.path, "pw").unwrap();
    let (ok, out) = r.cli_lines(&["abandon", held.to_str().unwrap()], "abandon\n");
    drop(guard);
    assert!(!ok && out.contains("in use") && held.is_file(), "{out}");
    std::fs::remove_file(&held).unwrap();

    // Something that is not an outbox payment is refused.
    let (ok, out) = r.cli_lines(&["abandon", r.path.to_str().unwrap()], "abandon\n");
    assert!(!ok && out.contains("not in an outbox"), "{out}");
}

// ---- Story 18.6 (DR-11): a node that delivers ten thousand dust notes --------------------------------------------------------------------------------------

/// `n` blocks, one public note of `amount` each, all paid to `pk` (the shape of `chain_with`, with the amount and the count a parameter).
fn dust_chain(pk: Field, n: u64, amount: u64) -> Chain {
    let mut h = Hasher::new().unwrap();
    let notes: Vec<Note> = (0..n).map(|i| Note { leaf_index: Some(i + 1), ..Note::new(&mut h, pk, amount, from_u64(500 + i), 0).unwrap() }).collect();
    let hashes: Vec<Field> = (1..=n).map(|k| h.sponge(&[from_u64(0xB10C), from_u64(k)]).unwrap()).collect();
    let leaves: Vec<Field> = std::iter::once(agc_constants::agc_network_leaf(agc_constants::Network::LocalNet)).chain(notes.iter().map(|x| x.commitment)).collect();
    let root = hand_root(&mut h, &leaves);
    Chain { notes, hashes, root }
}

/// The stated bound (Story 18.6): the wallet may write at most this many bytes PER BLOCK, counted as the largest file a save writes divided by K
/// (`SAVE_EVERY_BLOCKS`): between two saves a block writes nothing. 40 KiB a block is a 4 MB file at K = 100; ten thousand dust notes are 3.2 MB (about 310 B a
/// note in the JSON, a measured 31,576 B a block); before this story the same wallet wrote that whole file EVERY block.
const WRITE_PER_BLOCK_BOUND: u64 = 40 * 1024;

fn write_per_block(r: &Rig) -> u64 {
    std::fs::metadata(&r.path).unwrap().len() / wallet::store::SAVE_EVERY_BLOCKS
}

/// ⭐ **I/O rows S1, R1, D3 (Story 18.6, DR-11): a hostile node delivers 10,000 dust notes (one base unit each, 10,000 blocks) to the REAL binary.** The wallet
/// keeps every one (listed, count and total, apart from its balance), holds no Merkle path for any, and its write per block stays under
/// [`WRITE_PER_BLOCK_BOUND`]. A restore from the seed over the same chain, into a new wallet file, ends with the same dust list. NEGATIVE CONTROL: 2,000 notes
/// worth exactly the fee (not dust), EACH with a path, as the wallet kept them before Story 21.22, are OVER the bound by the same measure, so the bound can fail.
/// The wallet no longer lets them all have one (`notes_worth_exactly_a_fee_keep_the_store_under_a_stated_size`), so the control builds that tree itself.
#[test]
fn ten_thousand_dust_notes_from_a_hostile_node_keep_the_write_per_block_under_a_bound_and_a_restore_agrees() {
    let started = std::time::Instant::now();
    let r = rig("dust-10k");
    let c = dust_chain(r.pk, 10_000, 1);
    let root = c.root;
    let node = scan_node(c, root, |_| {});
    let (ok, out, err) = r.cli(&["scan", "--node", &node, "--network", "local"]);
    assert!(ok, "{out}{err}");
    let (dust, total, held, paths, last) = {
        let s = Store::open(&r.path, "pw").unwrap();
        let (d, t) = s.dust_summary();
        (s.dust_notes().unwrap(), (d, t), s.notes().unwrap().len(), s.tree_saved_size(), s.last_scanned_height())
    };
    assert_eq!((last, held, total), (10_000, 0, (10_000, 10_000)), "every dust note is kept, none is counted");
    assert_eq!(dust.len(), 10_000);
    let wpb = write_per_block(&r);
    assert!(wpb <= WRITE_PER_BLOCK_BOUND, "the write per block is {wpb} B, over the bound {WRITE_PER_BLOCK_BOUND}");
    eprintln!("[18.6] 10,000 dust notes: file {} B, write per block {wpb} B (bound {WRITE_PER_BLOCK_BOUND}), tree {paths} B, scan + checks took {:?}", std::fs::metadata(&r.path).unwrap().len(), started.elapsed());
    // D3: `list` shows the dust apart from the balance.
    let (ok, out, err) = r.cli(&["list", "--network", "local"]);
    assert!(ok, "{err}");
    assert!(out.contains("No coins yet.") && !out.contains("Total:"), "dust is not a balance: {out}");
    assert!(out.contains("Dust, not counted above: 0.000010000 AGC in 10000 note(s)"), "{out}");
    // R1: a restore from the seed, over the same chain, into a new wallet file.
    let (entropy, address) = {
        let s = Store::open(&r.path, "pw").unwrap();
        (s.entropy().unwrap().to_vec(), s.address().unwrap())
    };
    let path2 = r.dir().join("restored.agcw");
    drop(Store::create(&path2, "pw", Kdf::TESTING, &entropy, agc_constants::Network::LocalNet, &address, true).unwrap());
    let r2 = Rig { path: path2, wire: vec![], nullifier: [0; 32], pk: r.pk };
    let (ok, out, err) = r2.cli(&["scan", "--node", &node, "--network", "local"]);
    assert!(ok, "{out}{err}");
    let again = Store::open(&r2.path, "pw").unwrap();
    assert_eq!(again.dust_notes().unwrap(), dust, "a restore from the seed treats them the same way");
    assert_eq!(again.notes().unwrap().len(), 0);
    assert!(write_per_block(&r2) <= WRITE_PER_BLOCK_BOUND);
    // Negative control: what 2,000 notes of exactly the fee cost a wallet that keeps a path for each. Its file holds the tree, the checked copy of it, and one
    // record a note (at least 280 B).
    let fee = wallet::send::fee_for_size(wallet::send::wire_size());
    let cc = dust_chain(r.pk, 2_000, fee);
    let mut h = Hasher::new().unwrap();
    let mut every_path = NoteTree::seeded(&mut h, &agc_constants::agc_network_leaf(agc_constants::Network::LocalNet)).unwrap();
    let leaves: Vec<Field> = cc.notes.iter().map(|n| n.commitment).collect();
    every_path.apply_block(&mut h, 1, 1, &leaves, &(1..=2_000).collect::<Vec<u64>>()).unwrap();
    every_path.prune_undo_through(1);
    let cwpb = (2 * every_path.saved_size() as u64 + 2_000 * 280) / wallet::store::SAVE_EVERY_BLOCKS;
    assert!(cwpb > WRITE_PER_BLOCK_BOUND, "the control writes {cwpb} B a block: the bound can fail");
}

// ---- Story 21.22 (D-835, finding T7): notes worth a fee or more are bounded too ------------------------------------------------------------------------------

/// The most notes with a path, as `store::MAX_PATHED_NOTES` states it. A literal on purpose: this file compiles against the wallet before Story 21.22, where
/// the first test below fails.
const PATHS: usize = 512;

/// The leaves (of 1..=`up_to`) the wallet at `path` has a usable path for.
fn leaves_with_a_path(path: &Path, up_to: u64) -> Vec<u64> {
    let s = Store::open(path, "pw").unwrap();
    let mut h = Hasher::new().unwrap();
    (1..=up_to).filter(|i| s.membership(&mut h, *i).is_ok()).collect()
}

/// ⭐ **I/O rows B1 and B3, on the REAL binary: a node delivers 2,000 notes worth exactly a fee.** The write per block and the file stay under the stated
/// bound, [`PATHS`] of the notes have a path and are the balance, the rest are said apart with the way to spend them, and none is lost. Then the stated step:
/// two notes with a path are recorded spent (what `status` does for an included payment), `rescan` is run, and the two paths go to two notes that had none.
#[test]
fn notes_worth_exactly_a_fee_keep_the_store_under_a_stated_size() {
    const N: u64 = 2_000;
    let fee = wallet::send::fee_for_size(wallet::send::wire_size());
    let r = rig("fee-notes");
    let c = dust_chain(r.pk, N, fee);
    let (root, notes) = (c.root, c.notes.clone());
    let node = scan_node(c, root, |_| {});
    let (ok, out, err) = r.cli(&["scan", "--node", &node, "--network", "local"]);
    assert!(ok, "{out}{err}");
    let file = std::fs::metadata(&r.path).unwrap().len();
    let wpb = write_per_block(&r);
    assert!(wpb <= WRITE_PER_BLOCK_BOUND, "the write per block is {wpb} B (the file {file} B), over the bound {WRITE_PER_BLOCK_BOUND}");
    assert!(file <= wallet::store::SAVE_EVERY_BLOCKS * WRITE_PER_BLOCK_BOUND, "the file is {file} B, over the stated size");
    let (held, dust, tree) = {
        let s = Store::open(&r.path, "pw").unwrap();
        (s.notes().unwrap().len(), s.dust_summary(), s.tree_saved_size())
    };
    eprintln!("[21.22] {N} notes of one fee: file {file} B, write per block {wpb} B (bound {WRITE_PER_BLOCK_BOUND}), tree {tree} B, {held} notes with a path");
    assert_eq!((held, dust), (PATHS, (0, 0)), "{PATHS} are counted, and none of the rest is called dust");
    let first = leaves_with_a_path(&r.path, N);
    assert_eq!(first, (1..=PATHS as u64).collect::<Vec<_>>(), "equal notes: the first found keep the paths, and no later one takes one away");
    assert!(out.contains(&format!("at most {PATHS} notes. {} note(s) are held without one now", N as usize - PATHS)), "the scan says it: {out}");
    assert_eq!(out.matches("Found a payment").count(), N as usize, "every payment is announced, with a path or without");
    let (ok, listed, err) = r.cli(&["list", "--network", "local"]);
    assert!(ok, "{err}");
    let apart = format!("in {} note(s). A payment needs a note's path", N as usize - PATHS);
    assert!(listed.contains("Held without a path, not counted above: ") && listed.contains(&apart) && listed.contains("agc-wallet rescan"), "{listed}");
    assert!(!listed.contains("Dust, not counted above"), "{listed}");
    // The stated step. Two notes with a path are spent; `rescan` through the real binary records which notes they are before it forgets them.
    {
        let mut s = Store::open(&r.path, "pw").unwrap();
        let mut h = Hasher::new().unwrap();
        let keys = Keys::from_entropy(&s.entropy().unwrap(), agc_constants::Network::LocalNet, &mut h).unwrap();
        for n in &notes[..2] {
            let nf = n.nullifier(&mut h, keys.spend_key()).unwrap();
            s.mark_spent(&nf).unwrap();
        }
    }
    let (ok, out, err) = r.cli(&["rescan", "--node", &node, "--network", "local"]);
    assert!(ok, "{out}{err}");
    let after = leaves_with_a_path(&r.path, N);
    assert_eq!(after, (3..=PATHS as u64 + 2).collect::<Vec<_>>(), "the two spent notes take no path, and two that had none have one");
    assert!(write_per_block(&r) <= WRITE_PER_BLOCK_BOUND);
    let (ok, listed, err) = r.cli(&["list", "--network", "local"]);
    assert!(ok && listed.contains(&format!("in {} note(s). A payment needs a note's path", N as usize - PATHS - 2)), "no note was lost: {listed}{err}");
}

/// ⭐ **I/O row S1: `scan --second-node` is killed mid-scan.** While it runs, another command on the wallet is refused and a wallet file whose copy would have
/// the same name leaves the running scan's copy alone. Killed, it leaves the copy (and here the temporary file of a save cut short), which stay until the next
/// command that opens the wallet removes them. A wrong passphrase removes nothing.
#[test]
fn story_21_22_a_second_scan_copy_left_by_a_killed_process_is_removed() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let r = rig("killed-second");
    let c = chain_with(|_| r.pk);
    let root = c.root;
    let a = scan_node(c, root, |_| {});
    let asked = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let a2 = asked.clone();
    let stalls = serve(Arc::new(move |_: &str, _: &[u8]| {
        a2.store(true, std::sync::atomic::Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_secs(120));
        Err(tonic::Status::unavailable("stalled"))
    }));
    let mut child = Command::new(env!("CARGO_BIN_EXE_agc-wallet"))
        .args(["--wallet", r.path.to_str().unwrap(), "--passphrase-stdin", "scan", "--node", &a, "--second-node", &stalls, "--network", "local"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"pw\n").unwrap();
    let waited = std::time::Instant::now();
    while !asked.load(std::sync::atomic::Ordering::SeqCst) {
        if waited.elapsed() > std::time::Duration::from_secs(60) || child.try_wait().unwrap().is_some() {
            let _ = child.kill();
            panic!("the second node was never asked");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let copy = r.path.with_extension("agcw-second-scan");
    let lock = r.path.with_extension("agcw-second-scan.lock");
    let running = (copy.is_file(), r.cli(&["list", "--network", "local"]));
    // Another wallet file beside it, with the same name before the extension: opening it must not take the running scan's copy.
    let other = r.path.with_extension("other");
    std::fs::copy(&r.path, &other).unwrap();
    drop(Store::open(&other, "pw").unwrap());
    let still_there = copy.is_file();
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(running.0, "the copy exists while the second node is scanned");
    let (ok, _, err) = running.1;
    assert!(!ok && err.contains("in use"), "{err}");
    assert!(still_there, "a running scan's copy is never removed");
    // In between: the copy is left, with what a save cut short would leave beside it.
    let tmp = r.dir().join("w.agcw-second-scan.0123456789ab.tmp");
    std::fs::write(&tmp, b"a save cut short").unwrap();
    let not_ours = r.dir().join("w.agcw-second-scan.notes.tmp");
    std::fs::write(&not_ours, b"not a name a save makes").unwrap();
    assert!(copy.is_file() && lock.is_file(), "a killed process cannot remove its own copy");
    assert!(matches!(Store::open(&r.path, "wrong"), Err(wallet::store::StoreError::WrongPassphrase)));
    assert!(copy.is_file() && tmp.is_file(), "a wrong passphrase changes nothing");
    // The next command that opens the wallet.
    let (ok, out, err) = r.cli(&["list", "--network", "local"]);
    assert!(ok, "{out}{err}");
    assert!(!copy.exists(), "the copy is gone");
    assert!(!lock.exists() && !tmp.exists(), "and so are its lock marker and the temporary file");
    assert!(not_ours.is_file(), "a file this wallet never makes is left alone");
    assert_eq!(unspent_count(&r), HEIGHT as usize, "the wallet itself is untouched");
}

// ---- Story 21.6 (D-835, findings T19 and T20): a call ends, and the loopback rule judges the host that is connected to --------------------------------------

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use wallet::grpc::{GrpcChainSource, GrpcTransport, MAX_ANSWER_BYTES};
use wallet::submit::{SubmitError, Transport, TransportError};

/// What the raw node does with a request: its response headers and then this (except [`AfterHeaders::NotEvenHeaders`]).
#[derive(Clone, Copy, Debug)]
enum AfterHeaders {
    /// No response at all, not even headers.
    NotEvenHeaders,
    /// A whole empty message, and then neither trailers nor the end of the stream.
    NoTrailers,
    /// A whole empty message, then trailers that say INVALID_ARGUMENT.
    AnswerThenRefusal,
    /// Nothing, ever: the connection stays open.
    Nothing,
    /// A gRPC message of 1,000 bytes, one byte in a DATA frame every 100 ms: about 100 s in all.
    OneByteAtATime,
    /// The honest control: a whole empty message, then trailers that say OK.
    TheWholeAnswer,
    /// Two whole empty messages, then trailers that say OK.
    TwoAnswers,
}

/// One HTTP/2 frame (RFC 9113 section 4.1).
fn h2_frame(kind: u8, flags: u8, stream: u32, payload: &[u8]) -> Vec<u8> {
    let mut f = (payload.len() as u32).to_be_bytes()[1..].to_vec();
    f.extend([kind, flags]);
    f.extend(stream.to_be_bytes());
    f.extend_from_slice(payload);
    f
}

/// One connection of the raw node: the HTTP/2 handshake, then for each request that has wholly arrived, the response headers and what `after` says.
fn raw_connection(mut c: std::net::TcpStream, after: AfterHeaders, headers_sent: &AtomicUsize, dripped: &AtomicUsize) -> std::io::Result<()> {
    use std::io::{Read, Write};
    const DATA: u8 = 0;
    const HEADERS: u8 = 1;
    const SETTINGS: u8 = 4;
    const PING: u8 = 6;
    const END_STREAM: u8 = 0x1;
    const ACK: u8 = 0x1;
    const END_HEADERS: u8 = 0x4;
    let mut preface = [0u8; 24];
    c.read_exact(&mut preface)?;
    c.write_all(&h2_frame(SETTINGS, 0, 0, &[]))?;
    loop {
        let mut head = [0u8; 9];
        c.read_exact(&mut head)?;
        let mut payload = vec![0u8; u32::from_be_bytes([0, head[0], head[1], head[2]]) as usize];
        c.read_exact(&mut payload)?;
        let (kind, flags) = (head[3], head[4]);
        let stream = u32::from_be_bytes([head[5], head[6], head[7], head[8]]);
        match kind {
            SETTINGS if flags & ACK == 0 => c.write_all(&h2_frame(SETTINGS, ACK, 0, &[]))?,
            PING if flags & ACK == 0 => c.write_all(&h2_frame(PING, ACK, 0, &payload))?,
            DATA | HEADERS if stream != 0 && flags & END_STREAM != 0 => {
                if matches!(after, AfterHeaders::NotEvenHeaders) {
                    continue;
                }
                // HPACK (RFC 7541): `:status 200` is static entry 8; `content-type` is the name of static entry 31, with its value in the clear.
                let mut block = vec![0x88, 0x0f, 0x10, 16];
                block.extend_from_slice(b"application/grpc");
                c.write_all(&h2_frame(HEADERS, END_HEADERS, stream, &block))?;
                headers_sent.fetch_add(1, Ordering::SeqCst);
                match after {
                    AfterHeaders::NotEvenHeaders | AfterHeaders::Nothing => {},
                    AfterHeaders::NoTrailers => c.write_all(&h2_frame(DATA, 0, stream, &[0, 0, 0, 0, 0]))?,
                    AfterHeaders::OneByteAtATime => {
                        let mut message = vec![0u8, 0, 0, 3, 232];
                        message.resize(1_005, 0);
                        for byte in message {
                            std::thread::sleep(Duration::from_millis(100));
                            c.write_all(&h2_frame(DATA, 0, stream, &[byte]))?;
                            dripped.fetch_add(1, Ordering::SeqCst);
                        }
                    },
                    AfterHeaders::TheWholeAnswer | AfterHeaders::TwoAnswers | AfterHeaders::AnswerThenRefusal => {
                        let messages = if matches!(after, AfterHeaders::TwoAnswers) { 2 } else { 1 };
                        for _ in 0..messages {
                            c.write_all(&h2_frame(DATA, 0, stream, &[0, 0, 0, 0, 0]))?;
                        }
                        let mut trailers = vec![0x00, 11];
                        trailers.extend_from_slice(b"grpc-status");
                        // INVALID_ARGUMENT is status 3.
                        trailers.extend([1, if matches!(after, AfterHeaders::AnswerThenRefusal) { b'3' } else { b'0' }]);
                        c.write_all(&h2_frame(HEADERS, END_HEADERS | END_STREAM, stream, &trailers))?;
                    },
                }
            },
            _ => {},
        }
    }
}

/// A scripted HTTP/2 node written frame by frame, so that it can send headers and then hold back the body. Returns its address, the number of response
/// headers it sent and the number of body bytes it dripped.
fn raw_node(after: AfterHeaders) -> (String, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let (headers_sent, dripped): (Arc<AtomicUsize>, Arc<AtomicUsize>) = Default::default();
    let (h, d) = (headers_sent.clone(), dripped.clone());
    std::thread::spawn(move || {
        for c in listener.incoming() {
            let (h, d) = (h.clone(), d.clone());
            std::thread::spawn(move || {
                let _ = raw_connection(c.unwrap(), after, &h, &d);
            });
        }
    });
    (addr, headers_sent, dripped)
}

/// The deadline these tests give a transport, in place of the real one.
const TEST_DEADLINE: Duration = Duration::from_secs(2);
/// These tests' own limit on a call, so a call that never ends fails the test instead of hanging it. Longer than the 60 s request limit the wallet had
/// before Story 21.6, so a run against that code shows the limit did not end the call.
const OUTER_LIMIT: Duration = Duration::from_secs(75);

fn within<T: Send + 'static>(what: &str, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(OUTER_LIMIT).unwrap_or_else(|e| panic!("{what}: the call had not ended after {OUTER_LIMIT:?} ({e})"))
}

fn short_deadline(node: &str) -> GrpcTransport {
    GrpcTransport::new(node).unwrap().with_call_deadline(TEST_DEADLINE)
}

fn is_given_up_on(why: &str) -> bool {
    why.contains("did not finish answering within 2s") && why.contains("the node is not answering")
}

/// ⭐ **T19, I/O rows T1 and T2: a node sends the response headers and never the whole body** (nothing at all, then one byte at a time); also a node that
/// sends no headers, and one that sends the message and never the trailers. The call ends at the
/// deadline, says the node is not answering, and nothing is stored from it: the payment stays in the outbox and no note is marked spent. The scan's first
/// read ends the same way. CONTROL: the same raw node that sends the whole answer is believed, so the failures are the missing body's and not the script's.
#[test]
fn a_reply_whose_body_never_arrives_is_given_up_on() {
    for after in [AfterHeaders::Nothing, AfterHeaders::OneByteAtATime, AfterHeaders::NotEvenHeaders, AfterHeaders::NoTrailers] {
        let (node, headers_sent, dripped) = raw_node(after);
        let transport = short_deadline(&node);
        let (answer, took) = within("submit", move || {
            let started = Instant::now();
            (transport.submit(&vec![0x11u8; wallet::send::wire_size()]), started.elapsed())
        });
        let Err(TransportError::Unreachable(why)) = answer else { panic!("{after:?}: {answer:?}") };
        assert!(is_given_up_on(&why) && why.contains(&node), "{after:?}: {why}");
        assert!(took >= TEST_DEADLINE, "{after:?}: ended after {took:?}, before the deadline");
        assert!(took < TEST_DEADLINE * 10, "{after:?}: ended after {took:?}, long past the deadline it names");
        let sends_headers = usize::from(!matches!(after, AfterHeaders::NotEvenHeaders));
        assert_eq!(headers_sent.load(Ordering::SeqCst), sends_headers, "{after:?}: the headers the node sent");
        if matches!(after, AfterHeaders::OneByteAtATime) {
            assert!(dripped.load(Ordering::SeqCst) >= 5, "the body was arriving when the call was given up on");
        }
        // Where the payment is: nothing is stored from a call that was given up on.
        let r = rig(&format!("no-body-{after:?}"));
        let (file, path, transport) = (r.outbox().remove(0), r.path.clone(), short_deadline(&node));
        let settled = within("confirm", move || {
            let mut store = Store::open(&path, "pw").unwrap();
            wallet::submit::confirm(&file, &transport, &mut store)
        });
        let Err(SubmitError::Unreachable(why)) = settled else { panic!("{after:?}: {settled:?}") };
        assert!(is_given_up_on(&why), "{after:?}: {why}");
        assert_undecided(&r, &why);
        let mut source = GrpcChainSource::from_transport(short_deadline(&node));
        let tip = within("the scan's tip read", move || wallet::scan::ChainSource::tip(&mut source));
        let Err(wallet::scan::SourceError(why)) = tip else { panic!("{after:?}: {tip:?}") };
        assert!(is_given_up_on(&why), "{after:?}: {why}");
    }
    let (node, headers_sent, _) = raw_node(AfterHeaders::TheWholeAnswer);
    let transport = short_deadline(&node);
    assert_eq!(within("the control", move || transport.submit(&vec![0x11u8; wallet::send::wire_size()])), Ok(()));
    assert_eq!(headers_sent.load(Ordering::SeqCst), 1);
}

/// A protobuf message of exactly `len` bytes (`len` over 2 MiB) that every reply type reads as empty: one unknown field, number 100, of zeros.
fn padded_reply(len: usize) -> Vec<u8> {
    let mut m = Vec::with_capacity(len);
    prost::encoding::encode_key(100, prost::encoding::WireType::LengthDelimited, &mut m);
    let body = len - m.len() - 4; // a length between 2^21 and 2^28 takes four bytes
    prost::encoding::encode_varint(body as u64, &mut m);
    m.resize(len, 0);
    assert_eq!(m.len(), len);
    m
}

/// ⭐ **I/O row S1: an answer one byte over the decode limit is refused by name**, on a submit and on a read. CONTROL: an answer exactly at the limit is read.
#[test]
fn story_21_6_an_oversized_answer_is_refused() {
    let node_of = |len: usize| serve(Arc::new(move |_: &str, _: &[u8]| Ok(padded_reply(len))));
    let wire = vec![0x11u8; wallet::send::wire_size()];
    assert_eq!(GrpcTransport::new(&node_of(MAX_ANSWER_BYTES)).unwrap().submit(&wire), Ok(()), "an answer at the limit is read");
    let node = node_of(MAX_ANSWER_BYTES + 1);
    let t = GrpcTransport::new(&node).unwrap();
    for answer in [t.submit(&wire), t.public_notes(0, 0).map(|_| ())] {
        let Err(TransportError::Protocol(why)) = answer else { panic!("{answer:?}") };
        assert!(why.contains(&format!("over the {MAX_ANSWER_BYTES} bytes this wallet reads")), "{why}");
        assert!(why.contains(&(MAX_ANSWER_BYTES + 1).to_string()) && why.contains("nothing was taken from it"), "{why}");
    }
}

/// ⭐ **One request, one answer:** a second message in a reply is refused, so the size limit holds for the whole answer and not for each message of it. (The
/// control, the same raw node sending one message, is in `a_reply_whose_body_never_arrives_is_given_up_on`.)
#[test]
fn story_21_6_a_second_message_in_one_answer_is_refused() {
    let (node, headers_sent, _) = raw_node(AfterHeaders::TwoAnswers);
    let transport = short_deadline(&node);
    let answer = within("submit", move || transport.submit(&vec![0x11u8; wallet::send::wire_size()]));
    let Err(TransportError::Protocol(why)) = answer else { panic!("{answer:?}") };
    assert!(why.contains("more than one answer") && why.contains("nothing was taken from it"), "{why}");
    assert_eq!(headers_sent.load(Ordering::SeqCst), 1);
}

/// Story 21.6: the answer's own end is read. A message followed by an error status is that error, never a success.
#[test]
fn story_21_6_an_error_after_the_answer_is_not_an_answer() {
    let (node, headers_sent, _) = raw_node(AfterHeaders::AnswerThenRefusal);
    let transport = short_deadline(&node);
    let answer = within("submit", move || transport.submit(&vec![0x11u8; wallet::send::wire_size()]));
    assert!(matches!(answer, Err(TransportError::Rejected(_))), "{answer:?}");
    assert_eq!(headers_sent.load(Ordering::SeqCst), 1);
}

/// ⭐ **T20: text between a bracketed host and its port.** The library reports the bracket alone as the host, so such an address was judged loopback while
/// the address to dial carried the rest. It is no node address, with or without `--allow-plaintext`. CONTROL: a port, or nothing, after the host is taken.
#[test]
fn story_21_6_text_after_a_bracketed_host_is_refused() {
    let bad = ["[localhost].evil.invalid:1", "[LOCALHOST]5:1", "[127.0.0.1].evil.invalid:1", "[::1].evil.invalid:1", "x@[localhost].evil.invalid:1", "localhost:99999"];
    for node in bad {
        for allow in [false, true] {
            let e = GrpcTransport::new_with(node, allow).err().unwrap_or_else(|| panic!("{node} (allow {allow}) must be refused"));
            let TransportError::Unreachable(why) = e else { panic!("{node}: {e:?}") };
            assert!(why.contains("is not a node address"), "{node}: {why}");
        }
    }
    for node in ["[localhost]:1", "[::1]:1", "[::1]", "localhost", "127.0.0.1:65535"] {
        assert!(GrpcTransport::new(node).is_ok(), "{node}");
    }
}

/// ⭐ **T20, I/O rows L1 and L3: the host judged is the URI's own host, the one connected to.** A user part that looks like a loopback address does not make
/// an address loopback: it is refused without `--allow-plaintext`, by the library and by the real binary, and the refusal names the real host. A user part in
/// front of a real loopback address changes nothing, and the connection goes to that address.
#[test]
fn story_21_6_a_user_part_does_not_make_an_address_loopback() {
    for node in ["127.0.0.1:1@evil.invalid:1", "127.0.0.1@evil.invalid:1", "http://localhost@evil.invalid:1", "localhost:1@evil.invalid:1"] {
        let e = GrpcTransport::new(node).err().unwrap_or_else(|| panic!("{node} must be refused without --allow-plaintext"));
        let TransportError::Unreachable(why) = e else { panic!("{node}: {e:?}") };
        assert!(why.starts_with("evil.invalid: ") && why.contains("--allow-plaintext"), "{node}: {why}");
        assert!(GrpcTransport::new_with(node, true).is_ok(), "{node}: the user may accept plaintext");
    }
    let r = rig("user-part");
    let (ok, out, err) = r.cli(&["status", "--node", "127.0.0.1@evil.invalid:1", "--network", "local"]);
    assert!(!ok && format!("{out}{err}").contains("unencrypted beyond this machine"), "{out}{err}");
    assert_undecided(&r, &err);
    let node = serve(Arc::new(|_: &str, _: &[u8]| Ok(Vec::new())));
    let t = GrpcTransport::new(&format!("evil.invalid@{node}")).unwrap();
    assert_eq!(t.submit(&vec![0x11u8; wallet::send::wire_size()]), Ok(()), "the real host is the loopback stub");
    assert_eq!(t.node_name(), node, "the user part is not shown as part of the node's name");
}

/// Accepts every connection, counts it and drops it.
fn counting(listener: std::net::TcpListener) -> Arc<AtomicUsize> {
    let count: Arc<AtomicUsize> = Default::default();
    let seen = count.clone();
    std::thread::spawn(move || {
        for c in listener.incoming() {
            seen.fetch_add(1, Ordering::SeqCst);
            drop(c);
        }
    });
    count
}

/// ⭐ **T20, I/O row L2: `localhost` is the literal `127.0.0.1`.** Another local user's listener on `[::1]` at the same port is never reached: not when the
/// node answers on `127.0.0.1`, and not when nothing does (a resolver's second answer is never tried). CONTROL: the same listener, named `[::1]`, is reached
/// and counted. This test needs the IPv6 loopback.
#[test]
fn story_21_6_localhost_connects_to_the_literal_loopback_address() {
    let wire = vec![0x11u8; wallet::send::wire_size()];
    let (v4, v6) = (0..50)
        .find_map(|_| {
            let v4 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = v4.local_addr().unwrap().port();
            std::net::TcpListener::bind(("::1", port)).ok().map(|v6| (v4, v6))
        })
        .expect("a port free on both loopback addresses");
    let port = v4.local_addr().unwrap().port();
    let other = counting(v6);
    let seen = Authorities::default();
    serve_seeing(v4, Arc::new(|_: &str, _: &[u8]| Ok(Vec::new())), seen.clone());
    for name in ["localhost", "LOCALHOST", "http://localhost"] {
        assert_eq!(short_deadline(&format!("{name}:{port}")).submit(&wire), Ok(()), "{name}: the node on 127.0.0.1 answers");
    }
    // What the connection was made to, whatever this machine's resolver says of `localhost` (one that answers IPv4 only reaches the stub either way).
    assert_eq!(*seen.lock().unwrap(), vec![format!("127.0.0.1:{port}"); 3], "the literal address was dialled, not the name");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(other.load(Ordering::SeqCst), 0, "the listener on [::1] was not reached");

    // Nothing on 127.0.0.1 at this port: the wallet fails, and says which address `localhost` is.
    // The port is held on 127.0.0.1 by the near end of a connection, which answers nobody, so no other test's node can come to listen there.
    let far = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let (_held, alone) = (0..50)
        .find_map(|_| {
            let held = std::net::TcpStream::connect(far.local_addr().unwrap()).unwrap();
            let port = held.local_addr().unwrap().port();
            std::net::TcpListener::bind(("::1", port)).ok().map(|alone| (held, alone))
        })
        .expect("a port free on the IPv6 loopback");
    let port = alone.local_addr().unwrap().port();
    let other = counting(alone);
    let answer = short_deadline(&format!("localhost:{port}")).submit(&wire);
    let Err(TransportError::Unreachable(why)) = answer else { panic!("{answer:?}") };
    assert!(why.contains("cannot reach") && why.contains(&format!("localhost:{port}")) && why.contains("connects to localhost as 127.0.0.1"), "{why}");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(other.load(Ordering::SeqCst), 0, "the listener on [::1] was not reached");
    // Control: named by its own address it is reached (and, being no node, the call fails).
    assert!(short_deadline(&format!("[::1]:{port}")).submit(&wire).is_err());
    std::thread::sleep(Duration::from_millis(200));
    assert!(other.load(Ordering::SeqCst) >= 1, "the counter counts");
}

/// Story 21.6: the shorter deadline is a TEST deadline. No shipped line of the wallet calls `with_call_deadline`.
#[test]
fn story_21_6_no_shipped_code_sets_a_test_deadline() {
    fn calls(code: &str) -> bool {
        code.lines().filter(|l| !l.trim_start().starts_with("//")).any(|l| l.contains(".with_call_deadline(") || l.contains("::with_call_deadline"))
    }
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = files_in(&src, "rs");
    // Story 21.18 (the close run): `src/evidence/` holds the chain check's test file, so the directories of `src` are read too, one level down; a directory
    // below THOSE is still a stop (it would be read by nobody).
    for e in std::fs::read_dir(&src).unwrap() {
        let path = e.unwrap().path();
        if path.is_dir() {
            assert!(std::fs::read_dir(&path).unwrap().all(|e| e.unwrap().path().is_file()), "{} gained a directory: read it too", path.display());
            files.extend(files_in(&path, "rs"));
        }
    }
    files.sort();
    assert!(files.len() > 10, "found the source");
    for f in &files {
        let code = std::fs::read_to_string(f).unwrap();
        // Each file's unit tests are its last item.
        let shipped = code.split_once("#[cfg(test)]\nmod tests {").map_or(code.as_str(), |(shipped, _)| shipped);
        assert!(!calls(shipped), "{} sets a test deadline", f.display());
    }
    // Controls: the scan finds a line that calls, and passes over a comment that names the call.
    assert!(calls("    let t = transport.with_call_deadline(d);"));
    assert!(!calls("    /// see `.with_call_deadline(` above"));
}
