//! Story 22.9 (D-836, findings L12 and L8 c): **the height a scan resumes from does not name this wallet to a node, beyond a bucket.** Run:
//! `cargo test --release --locked --features test-esk story_22_9_ -- --test-threads=1` (from `wallet/`). `[CANDIDATE]`; nothing clears I-9.
//!
//! A fake node plays the three reads of a scan over a SCRIPTED transport (`GrpcTransport::scripted`: the real encoding and the real checks on every answer, no
//! socket) and every request's path and protobuf bytes are recorded. Wallets that stopped at different heights of one bucket scan the same chain; the byte
//! sequences they send in their NEXT scan must be identical. A negative control (a source that reads no cover, as the wallet did before this story) is shown to FAIL
//! the same comparison, so the comparison is able to fail. The node's messages are re-declared here, as the wallet re-declares them in `src/grpc.rs`: the wire is
//! the contract, not a shared type. (The two tests about a payment's bytes and a payment let go are in `tests/route.rs`, which has the rig for them.)
//!
//! The chain is 300 blocks (MainNet's epoch, so every block is in epoch 0), most of them empty, a few holding a first payment's two outputs. The node serves a
//! PREFIX of it (`Cfg::upto`) to bring a wallet to a stored height, then the whole chain.
#[path = "common/stub.rs"]
mod stub;

use prost::Message;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use wallet::enc::ScanKey;
use wallet::grpc::{parse_scan_bucket, scan_bucket_line, window_start, GrpcChainSource, GrpcTransport, ScriptedWire, ENCRYPTED_WINDOW, HEADER_WINDOW, PUBLIC_NOTES_WINDOW};
use wallet::hash::{Field, Hasher};
use wallet::keys::Keys;
use wallet::pair::{handshake, seal_change, seal_recipient};
use wallet::route;
use wallet::scan::{sync, BlockMeta, ChainSource, CompactOutput, FullOutput, HeaderAnswer, ScanReport, SourceError, Tip};
use wallet::store::{Kdf, Store};
use wallet::submit::TransportError;

// ---- the node's messages (field numbers from base_node.proto) ----------------------------------------------------------------

#[derive(Clone, PartialEq, prost::Message)]
struct PublicNotesReq {
    #[prost(uint64, tag = "1")]
    start_height: u64,
    #[prost(uint64, tag = "2")]
    end_height: u64,
}
#[derive(Clone, PartialEq, prost::Message)]
struct PublicNotesResp {
    #[prost(uint64, tag = "1")]
    tip_height: u64,
    #[prost(bytes = "vec", tag = "2")]
    tip_hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    max_range: u64,
    #[prost(message, repeated, tag = "4")]
    blocks: Vec<PublicBlock>,
    #[prost(bytes = "vec", tag = "5")]
    tip_note_root: Vec<u8>,
}
#[derive(Clone, PartialEq, prost::Message)]
struct PublicBlock {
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
}
#[derive(Clone, PartialEq, prost::Message)]
struct EncReq {
    #[prost(uint64, tag = "1")]
    start_height: u64,
    #[prost(uint64, tag = "2")]
    end_height: u64,
    #[prost(message, optional, tag = "3")]
    cursor: Option<Cursor>,
}
#[derive(Clone, PartialEq, prost::Message)]
struct Cursor {
    #[prost(uint64, tag = "1")]
    height: u64,
    #[prost(uint32, tag = "2")]
    payment_index: u32,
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
    outputs: Vec<EncOutput>,
    #[prost(bytes = "vec", repeated, tag = "6")]
    nullifiers: Vec<Vec<u8>>,
}
#[derive(Clone, PartialEq, prost::Message)]
struct EncOutput {
    #[prost(uint32, tag = "1")]
    offset: u32,
    #[prost(uint32, tag = "3")]
    tag: u32,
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
#[derive(Clone, PartialEq, prost::Message)]
struct HdrReq {
    #[prost(uint64, tag = "1")]
    start_height: u64,
    #[prost(uint64, tag = "2")]
    end_height: u64,
}
#[derive(Clone, PartialEq, prost::Message)]
struct HdrResp {
    #[prost(uint64, tag = "1")]
    tip_height: u64,
    #[prost(bytes = "vec", tag = "2")]
    tip_hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    max_range: u64,
    #[prost(bytes = "vec", repeated, tag = "4")]
    headers: Vec<Vec<u8>>,
}

// ---- a chain ---------------------------------------------------------------------------------------------------------------------

const TIP: usize = 300;

#[derive(Clone)]
struct Out {
    tag: [u8; 4],
    trailer: Option<Vec<u8>>,
    commitment: Field,
    ciphertext: [u8; 40],
}

#[derive(Clone)]
struct Blk {
    hash: Field,
    prev: Field,
    outs: Vec<Out>,
    nullifiers: Vec<Field>,
}

struct World {
    blocks: Vec<Blk>,
    /// `roots[i]`: the note tree's root after block `i` (block 0 is the genesis: the network's first leaf alone).
    roots: Vec<Field>,
}

impl World {
    fn first_index(&self, height: u64) -> u64 {
        1 + self.blocks[..height as usize].iter().map(|b| b.outs.len() as u64).sum::<u64>()
    }
}

fn rand_seed() -> [u8; 32] {
    use rand::RngCore;
    let mut r = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut r);
    r
}

/// A first payment's two outputs: slot 0 pays `to` (found by the handshake trailer), slot 1 is the change of `change_of`.
fn pair(h: &mut Hasher, to: &Keys, change_of: &Keys) -> Vec<Out> {
    let hs = handshake(to.pair_address()).unwrap();
    let (rs0, rs1) = (rand_seed(), rand_seed());
    let o0 = seal_recipient(h, &hs.pair_key, 0, &to.address().pk, 1_000_000, &rs0, 0).unwrap();
    let o1 = seal_change(h, change_of.pair_keys().change_secret(), &change_of.address().pk, 2_000_000, &rs1, 0).unwrap();
    vec![
        Out { tag: o0.tag, trailer: Some(hs.trailer.to_vec()), commitment: o0.commitment, ciphertext: o0.ciphertext },
        Out { tag: o1.tag, trailer: None, commitment: o1.commitment, ciphertext: o1.ciphertext },
    ]
}

/// 300 blocks. `me` is paid in blocks 10, 100, 195 and 205; blocks 30, 120 and 198 hold payments between strangers; every other block is empty.
fn world(me: &Keys, filler: &Keys) -> Arc<World> {
    let mut h = Hasher::new().unwrap();
    let mut blocks = vec![Blk { hash: [0; 32], prev: [0; 32], outs: vec![], nullifiers: vec![] }];
    for height in 1..=TIP {
        let outs = match height {
            10 | 100 | 195 | 205 => pair(&mut h, me, filler),
            30 | 120 | 198 => pair(&mut h, filler, filler),
            _ => vec![],
        };
        let nullifiers = (0..outs.len() / 2)
            .map(|i| {
                let mut nf = [0x2E; 32];
                (nf[0], nf[1], nf[2], nf[3]) = (0x01, (height % 251) as u8, (height / 251) as u8, i as u8);
                nf
            })
            .collect();
        let prev = if height == 1 { wallet::chain::genesis_id(agc_constants::Network::MainNet) } else { blocks[height - 1].hash };
        let mut hash = [0u8; 32];
        hash[0] = 0xB0;
        hash[1..9].copy_from_slice(&(height as u64).to_be_bytes());
        blocks.push(Blk { hash, prev, outs, nullifiers });
    }
    let mut w = World { blocks, roots: Vec::new() };
    let mut t = wallet::tree::NoteTree::new();
    t.apply_block(&mut h, 0, 0, &[agc_constants::agc_network_leaf(agc_constants::Network::MainNet)], &[]).unwrap();
    w.roots.push(t.root(&mut h).unwrap());
    for i in 1..=TIP {
        let leaves: Vec<Field> = w.blocks[i].outs.iter().map(|o| o.commitment).collect();
        t.apply_block(&mut h, i as u64, w.first_index(i as u64), &leaves, &[]).unwrap();
        w.roots.push(t.root(&mut h).unwrap());
    }
    Arc::new(w)
}

type Log = Arc<Mutex<Vec<(String, Vec<u8>)>>>;
/// A change to an answer before the wallet sees it: `(route name, request bytes, answer bytes) -> answer bytes`.
type Tamper = Arc<dyn Fn(&str, &[u8], Vec<u8>) -> Vec<u8> + Send + Sync>;

/// What the fake node is: how much of the chain it has (`upto`) and the caps it says it serves.
#[derive(Clone, Copy)]
struct Cfg {
    upto: usize,
    pub_cap: u64,
    enc_cap: u64,
}

impl Cfg {
    fn new() -> Cfg {
        Cfg { upto: TIP, pub_cap: 128, enc_cap: 32 }
    }
    fn to(self, upto: usize) -> Cfg {
        Cfg { upto, ..self }
    }
}

fn epoch_at(height: u64) -> u32 {
    wallet::view::epoch_of_height(agc_constants::Network::MainNet, height)
}

/// The fake node's wire: answers every read from the first `cfg.upto + 1` blocks of `world` (blocks `0..=upto`), records `(path, request bytes)`, and offers no
/// header route (the wallet reads it as "not offered", once).
fn node_wire(world: Arc<World>, cfg: Cfg, log: Log, tamper: Option<Tamper>) -> ScriptedWire {
    Box::new(move |path: &str, bytes: &[u8]| {
        log.lock().unwrap().push((path.to_string(), bytes.to_vec()));
        let tip_height = cfg.upto as u64;
        let tip_hash = world.blocks[cfg.upto].hash;
        let name = path.rsplit('/').next().unwrap();
        let answer = match name {
            "GetAgcPublicNotes" => {
                let r = PublicNotesReq::decode(bytes).unwrap();
                let end = r.end_height.min(r.start_height + cfg.pub_cap).min(tip_height + 1);
                let blocks = (r.start_height..end)
                    .map(|h| {
                        let b = &world.blocks[h as usize];
                        PublicBlock { height: h, hash: b.hash.to_vec(), prev_hash: b.prev.to_vec(), epoch: epoch_at(h), first_index: world.first_index(h), output_count: b.outs.len() as u32 }
                    })
                    .collect();
                PublicNotesResp { tip_height, tip_hash: tip_hash.to_vec(), max_range: cfg.pub_cap, blocks, tip_note_root: world.roots[cfg.upto].to_vec() }.encode_to_vec()
            },
            "GetAgcEncryptedOutputs" => {
                let r = EncReq::decode(bytes).unwrap();
                let end = r.end_height.min(r.start_height + cfg.enc_cap).min(tip_height + 1);
                let blocks: Vec<EncBlock> = (r.start_height..end)
                    .map(|h| {
                        let b = &world.blocks[h as usize];
                        EncBlock {
                            height: h,
                            hash: b.hash.to_vec(),
                            first_index: world.first_index(h),
                            output_count: b.outs.len() as u32,
                            outputs: b.outs.iter().enumerate().map(|(i, o)| EncOutput { offset: i as u32, tag: u32::from_be_bytes(o.tag), trailer: o.trailer.clone().unwrap_or_default() }).collect(),
                            nullifiers: b.nullifiers.iter().map(|n| n.to_vec()).collect(),
                        }
                    })
                    .collect();
                let next = r.start_height + blocks.len() as u64;
                EncResp { tip_height, tip_hash: tip_hash.to_vec(), max_range: cfg.enc_cap, max_outputs: 1 << 20, blocks, next_height: next }.encode_to_vec()
            },
            "GetAgcCiphertexts" => {
                let r = CtReq::decode(bytes).unwrap();
                let b = &world.blocks[r.height as usize];
                CtResp {
                    height: r.height,
                    hash: b.hash.to_vec(),
                    max_positions: 4_096,
                    outputs: r.positions.iter().map(|&p| Ct { offset: p, commitment: b.outs[p as usize].commitment.to_vec(), ciphertext: b.outs[p as usize].ciphertext.to_vec() }).collect(),
                }
                .encode_to_vec()
            },
            other => return Err(TransportError::Unreachable(format!("the fake node does not serve {other} ({})", tonic::Code::PermissionDenied))),
        };
        Ok(match &tamper {
            Some(t) => t(name, bytes, answer),
            None => answer,
        })
    })
}

// ---- wallets -----------------------------------------------------------------------------------------------------------------

struct Wallet {
    h: Hasher,
    key: ScanKey,
    store: Store,
}

/// A wallet of the seed `entropy`, on LocalNet (the keys differ by seed; the chain is read as MainNet's, as `tests/queries.rs` does).
fn wallet_of(tag: &str, entropy: &[u8]) -> Wallet {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let mut h = Hasher::new().unwrap();
    let keys = Keys::from_entropy(entropy, agc_constants::Network::LocalNet, &mut h).unwrap();
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("agc-22-9-test-{}-{tag}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Store::create(&dir.join("w.agcw"), "pw", Kdf::TESTING, entropy, agc_constants::Network::LocalNet, keys.address(), true).unwrap();
    let key = ScanKey::from_keys(&keys).unwrap();
    Wallet { h, key, store }
}

fn seed() -> Vec<u8> {
    let mut h = Hasher::new().unwrap();
    let (entropy, _) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    entropy.to_vec()
}

fn keys_of(entropy: &[u8]) -> Keys {
    let mut h = Hasher::new().unwrap();
    Keys::from_entropy(entropy, agc_constants::Network::LocalNet, &mut h).unwrap()
}

/// What a scan sent, in order, and what it reported.
struct Run {
    log: Vec<(String, Vec<u8>)>,
    report: ScanReport,
}

fn scan_with(w: &mut Wallet, world: &Arc<World>, cfg: Cfg, bucket: u64, tamper: Option<Tamper>) -> Run {
    let log: Log = Default::default();
    let mut source = GrpcChainSource::from_transport(GrpcTransport::scripted(node_wire(world.clone(), cfg, log.clone(), tamper))).with_scan_bucket(bucket);
    let report = sync(&mut w.store, &w.key, &mut source, &mut w.h).unwrap();
    let log = log.lock().unwrap().clone();
    Run { log, report }
}

fn scan(w: &mut Wallet, world: &Arc<World>, cfg: Cfg) -> Run {
    scan_with(w, world, cfg, 0, None)
}

/// A wallet of `entropy` brought to the stored height `stop` by scanning a prefix of the chain, then the whole chain: the second scan's run.
fn second_scan(entropy: &[u8], world: &Arc<World>, cfg: Cfg, bucket: u64, stop: usize) -> (Wallet, Run) {
    let mut w = wallet_of(&format!("stop{stop}"), entropy);
    scan_with(&mut w, world, cfg.to(stop), bucket, None);
    assert_eq!(w.store.last_scanned_height(), stop as u64);
    let run = scan_with(&mut w, world, cfg, bucket, None);
    assert_eq!(w.store.last_scanned_height(), cfg.upto as u64);
    (w, run)
}

fn publics(log: &[(String, Vec<u8>)]) -> Vec<(u64, u64)> {
    log.iter().filter(|(p, _)| p.ends_with("/GetAgcPublicNotes")).map(|(_, b)| PublicNotesReq::decode(b.as_slice()).unwrap()).map(|r| (r.start_height, r.end_height)).collect()
}
fn encs(log: &[(String, Vec<u8>)]) -> Vec<(u64, u64, bool)> {
    log.iter().filter(|(p, _)| p.ends_with("/GetAgcEncryptedOutputs")).map(|(_, b)| EncReq::decode(b.as_slice()).unwrap()).map(|r| (r.start_height, r.end_height, r.cursor.is_some())).collect()
}
fn cts(log: &[(String, Vec<u8>)]) -> Vec<u64> {
    log.iter().filter(|(p, _)| p.ends_with("/GetAgcCiphertexts")).map(|(_, b)| CtReq::decode(b.as_slice()).unwrap().height).collect()
}
fn hdrs(log: &[(String, Vec<u8>)]) -> Vec<(u64, u64)> {
    log.iter().filter(|(p, _)| p.ends_with("/GetAgcHeaderRange")).map(|(_, b)| HdrReq::decode(b.as_slice()).unwrap()).map(|r| (r.start_height, r.end_height)).collect()
}

/// The source as it was before this story: aligned windows, but no cover read. The negative control.
struct NoCover(GrpcChainSource);

impl ChainSource for NoCover {
    fn tip(&mut self) -> Result<Tip, SourceError> {
        self.0.tip()
    }
    fn block_meta(&mut self, height: u64) -> Result<BlockMeta, SourceError> {
        self.0.block_meta(height)
    }
    fn compact_outputs(&mut self, height: u64) -> Result<Vec<CompactOutput>, SourceError> {
        self.0.compact_outputs(height)
    }
    fn full_outputs(&mut self, height: u64, positions: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        self.0.full_outputs(height, positions)
    }
    fn block_nullifiers(&mut self, height: u64) -> Result<Vec<Field>, SourceError> {
        self.0.block_nullifiers(height)
    }
    fn public_notes(&mut self, height: u64) -> Result<Vec<wallet::scan::PublicNote>, SourceError> {
        self.0.public_notes(height)
    }
    fn serves_encrypted_outputs(&self) -> bool {
        self.0.serves_encrypted_outputs()
    }
    fn node_sync(&self) -> wallet::node_sync::NodeSync {
        self.0.node_sync()
    }
    fn node_name(&self) -> String {
        self.0.node_name()
    }
    fn serves_tree(&self) -> bool {
        self.0.serves_tree()
    }
    fn block_leaves(&mut self, height: u64) -> Result<Option<Vec<Field>>, SourceError> {
        self.0.block_leaves(height)
    }
    fn genesis_leaf(&self) -> Option<Field> {
        self.0.genesis_leaf()
    }
    fn network(&self) -> agc_constants::Network {
        self.0.network()
    }
    fn genesis_id(&self) -> Option<Field> {
        self.0.genesis_id()
    }
    fn block_header(&mut self, height: u64) -> Result<HeaderAnswer, SourceError> {
        self.0.block_header(height)
    }
    fn served_by(&self) -> String {
        self.0.served_by()
    }
    fn tip_note_root(&mut self) -> Result<Option<Field>, SourceError> {
        self.0.tip_note_root()
    }
    // `cover_from` is the default: the height itself, so no block is read again.
}

/// The second scan of a wallet stopped at `stop`, over a source that reads no cover.
fn second_scan_without_cover(entropy: &[u8], world: &Arc<World>, stop: usize) -> Vec<(String, Vec<u8>)> {
    let mut w = wallet_of(&format!("nocover{stop}"), entropy);
    scan_with(&mut w, world, Cfg::new().to(stop), 0, None);
    let log: Log = Default::default();
    let mut source = NoCover(GrpcChainSource::from_transport(GrpcTransport::scripted(node_wire(world.clone(), Cfg::new(), log.clone(), None))));
    sync(&mut w.store, &w.key, &mut source, &mut w.h).unwrap();
    let l = log.lock().unwrap().clone();
    l
}

// ---- the tests -----------------------------------------------------------------------------------------------------------------

/// Two wallets that stopped at different heights of one bucket send the same bytes in the same order for the whole of their next scan; a wallet that stopped in the next
/// bucket does not (it is told apart: a bucket is what the node learns); a wallet that holds notes and one that holds none send the same bytes; and a source that reads
/// no cover (the wallet before this story, with aligned windows only) fails the first comparison, so the comparison can fail.
/// Wrong behaviour this would let through: the first `GetAgcCiphertexts` request (and the first pass-1 read) naming the exact block the wallet stopped after.
#[test]
fn story_22_9_two_wallets_at_different_scan_heights_send_the_same_first_request() {
    let (me, stranger) = (seed(), seed());
    let filler = keys_of(&seed());
    let w = world(&keys_of(&me), &filler);
    let (_, a) = second_scan(&me, &w, Cfg::new(), 0, 203);
    let (_, b) = second_scan(&me, &w, Cfg::new(), 0, 207);
    assert!(!a.log.is_empty());
    assert_eq!(a.log, b.log, "stopped at 203 and at 207, one 16-block bucket (193 to 208) and one 128-block one (129 to 256): the same requests, byte for byte, in order");
    let (_, holds_none) = second_scan(&stranger, &w, Cfg::new(), 0, 203);
    assert_eq!(a.log, holds_none.log, "a wallet that holds notes and one that holds none send the same bytes");
    let (_, next_bucket) = second_scan(&me, &w, Cfg::new(), 0, 209);
    assert_ne!(a.log, next_bucket.log, "the bucket is what the node learns: 209 is in the next one");
    // The control: with no cover read the same two wallets are told apart.
    assert_ne!(second_scan_without_cover(&me, &w, 203), second_scan_without_cover(&me, &w, 207), "without the cover read the exact height reaches the node");
}

/// Every window starts at a multiple of its span counted from block 1: public notes (128, or the node's smaller cap), pass 1 (16), headers (128; the tip's alone
/// excepted). Wrong behaviour this would let through: a window that starts at the wallet's own height, which says where the wallet stopped.
#[test]
fn story_22_9_every_window_starts_at_a_multiple_of_its_span_counted_from_block_1() {
    let (me, filler) = (seed(), keys_of(&seed()));
    let w = world(&keys_of(&me), &filler);
    for (cfg, span) in [(Cfg::new(), PUBLIC_NOTES_WINDOW), (Cfg { pub_cap: 64, ..Cfg::new() }, 64)] {
        for stop in [1usize, 2, 17, 128, 129, 203, 255, TIP] {
            let (_, run) = second_scan(&me, &w, cfg, 0, stop);
            for (s, e) in publics(&run.log).into_iter().filter(|(s, e)| s != e) {
                assert_eq!((s - 1) % span, 0, "stopped at {stop}, span {span}: public notes ({s}, {e})");
            }
            for (s, e, cursor) in encs(&run.log).into_iter().filter(|(_, _, cursor)| !cursor) {
                assert_eq!((s - 1) % ENCRYPTED_WINDOW, 0, "stopped at {stop}: pass 1 ({s}, {e}, cursor {cursor})");
            }
            // The fake node offers no header route: the wallet asks once, for the tip's header alone.
            assert!(hdrs(&run.log).iter().all(|(s, e)| e - s == 1 && *s == TIP as u64), "{:?}", hdrs(&run.log));
        }
    }
    // The header window, over a node that serves the route: aligned, and the tip's own header read alone.
    let log: Log = Default::default();
    let mut src = header_source(TIP as u64, None, log.clone());
    src.tip().unwrap();
    for height in [203u64, 130, 129, 257, TIP as u64] {
        assert!(matches!(src.block_header(height).unwrap(), HeaderAnswer::Header(_)));
    }
    let asked = hdrs(&log.lock().unwrap());
    for (s, e) in &asked {
        assert!(*e - *s == 1 && *s == TIP as u64 || (*s - 1) % HEADER_WINDOW == 0, "header ({s}, {e})");
    }
    assert_eq!(asked[0], (129, 257), "the window that holds block 203, not one that starts at it");
    assert_eq!(asked.iter().filter(|(s, _)| *s == 129).count(), 1, "block 130 and 129 came from the window already read");
}

/// The blocks below the resume height are read again and discarded: the wallet ends in the state of one that scanned the whole chain at once; none of them is counted,
/// stored twice or reported twice; and a cover block whose served hash is not the stored one restarts the scan as a chain that moved, and a foreign block is never stored.
/// Wrong behaviour this would let through: a cover block that is scanned for notes (a note reported twice, or stored twice), or one that is trusted unchecked.
#[test]
fn story_22_9_the_blocks_before_the_resume_height_are_read_and_not_stored_twice() {
    let (me, filler) = (seed(), keys_of(&seed()));
    let w = world(&keys_of(&me), &filler);
    let (split, run) = second_scan(&me, &w, Cfg::new(), 0, 203);
    let mut whole = wallet_of("whole", &me);
    let whole_run = scan(&mut whole, &w, Cfg::new());
    assert_eq!(run.report.cover_blocks, 203 - 192, "193 to 203");
    assert_eq!(whole_run.report.cover_blocks, 0);
    let commitments = |s: &Store| {
        let mut c: Vec<Field> = s.notes().unwrap().iter().map(|n| n.commitment).collect();
        c.sort();
        c
    };
    assert_eq!(commitments(&split.store), commitments(&whole.store));
    assert_eq!(commitments(&whole.store).len(), 4, "blocks 10, 100, 195 and 205");
    assert_eq!(split.store.scanned_heights_desc(), whole.store.scanned_heights_desc(), "the same stored blocks, none twice");
    assert_eq!(split.store.last_scanned_height(), whole.store.last_scanned_height());
    assert_eq!(run.report.found.iter().map(|f| f.height).collect::<Vec<_>>(), vec![205], "block 195 is in the cover and was found by the first scan: not reported again");
    assert!(run.report.duplicates.is_empty());
    // A node that serves another hash for block 195 once: the cover reaches it, the scan goes back to find the fork, and the right chain is stored.
    let once = Arc::new(AtomicBool::new(false));
    let tamper: Tamper = Arc::new(move |name: &str, _: &[u8], answer: Vec<u8>| {
        if name != "GetAgcPublicNotes" || once.load(Ordering::SeqCst) {
            return answer;
        }
        let mut r = PublicNotesResp::decode(answer.as_slice()).unwrap();
        if !r.blocks.iter().any(|b| b.height == 195) {
            return answer;
        }
        once.store(true, Ordering::SeqCst);
        for b in &mut r.blocks {
            match b.height {
                195 => b.hash[1] ^= 1,
                196 => b.prev_hash[1] ^= 1,
                _ => {},
            }
        }
        r.encode_to_vec()
    });
    let mut moved = wallet_of("moved", &me);
    scan_with(&mut moved, &w, Cfg::new().to(203), 0, None);
    let run = scan_with(&mut moved, &w, Cfg::new(), 0, Some(tamper));
    assert_eq!(run.report.cover_blocks, 2 + 11, "193 and 194, then the scan went back and read 193 to 203");
    assert_eq!(moved.store.block_hash(195), Some(w.blocks[195].hash), "the foreign block was never stored");
    assert_eq!(commitments(&moved.store), commitments(&whole.store));
    assert_eq!(moved.store.last_scanned_height(), TIP as u64);
}

/// A first scan reads no cover and starts at block 1; a wallet that is up to date sends no pass-1 request, and its one public window is the one that holds the tip,
/// the same for every up-to-date wallet. Wrong behaviour this would let through: a cover for a scan that has nothing to cover, or a window at the wallet's height.
#[test]
fn story_22_9_a_first_scan_and_an_up_to_date_wallet_read_no_cover() {
    let (me, filler) = (seed(), keys_of(&seed()));
    let w = world(&keys_of(&me), &filler);
    let mut first = wallet_of("first", &me);
    let run = scan(&mut first, &w, Cfg::new());
    assert_eq!(run.report.cover_blocks, 0);
    assert_eq!(publics(&run.log).iter().find(|(s, e)| s != e).map(|(s, _)| *s), Some(1), "the first window starts at block 1");
    assert_eq!(encs(&run.log).first().map(|(s, _, _)| *s), Some(1));
    let mut logs = Vec::new();
    for entropy in [me.clone(), seed()] {
        let (mut up, _) = second_scan(&entropy, &w, Cfg::new(), 0, 150);
        let run = scan(&mut up, &w, Cfg::new());
        assert_eq!(run.report.cover_blocks, 0, "nothing to read: the wallet is at the tip");
        assert!(encs(&run.log).is_empty() && cts(&run.log).is_empty(), "no pass-1 or pass-2 request at all");
        let windows: Vec<(u64, u64)> = publics(&run.log).into_iter().filter(|(s, e)| s != e).collect();
        assert_eq!(windows, vec![(window_start(TIP as u64, PUBLIC_NOTES_WINDOW), window_start(TIP as u64, PUBLIC_NOTES_WINDOW) + PUBLIC_NOTES_WINDOW)], "the one window that holds the tip");
        logs.push(run.log);
    }
    assert_eq!(logs[0], logs[1], "every up-to-date wallet sends the same bytes");
}

/// `rescan --from H` is a rollback and then an ordinary scan: it asks what a scan from the bucket of H asks, so it names H to within a bucket. Wrong behaviour this
/// would let through: a rescan whose first request is the block H the user named.
#[test]
fn story_22_9_rescan_from_a_height_asks_what_a_scan_from_its_bucket_asks() {
    let (me, filler) = (seed(), keys_of(&seed()));
    let w = world(&keys_of(&me), &filler);
    let rescanned = |from: u64| {
        let mut r = wallet_of(&format!("rescan{from}"), &me);
        scan(&mut r, &w, Cfg::new());
        r.store.rescan(from).unwrap();
        assert_eq!(r.store.last_scanned_height(), from - 1);
        scan(&mut r, &w, Cfg::new()).log
    };
    let (_, stopped_215) = second_scan(&me, &w, Cfg::new(), 0, 215);
    assert_eq!(rescanned(210), stopped_215.log, "210 and 216 are in one bucket (209 to 224)");
    assert_ne!(rescanned(250), stopped_215.log, "250 is in another");
}

/// `--scan-bucket 64` rounds the start down to a multiple of 64 and costs at most 63 blocks; the default costs at most 15 for every stopped height of the chain.
/// Wrong behaviour this would let through: a wider bucket that is not applied, or a cover that reads more than a bucket.
#[test]
fn story_22_9_a_scan_bucket_rounds_the_start_down_and_costs_at_most_one_bucket() {
    let (me, filler) = (seed(), keys_of(&seed()));
    let w = world(&keys_of(&me), &filler);
    let mut logs = Vec::new();
    for stop in [130usize, 150, 190] {
        let (_, run) = second_scan(&me, &w, Cfg::new(), 64, stop);
        assert!(run.report.cover_blocks <= 63);
        let h = stop as u64 + 1;
        let paying_blocks_in_cover = (129..h).filter(|b| !w.blocks[*b as usize].outs.is_empty()).count();
        let asked_in_cover = cts(&run.log).into_iter().filter(|b| (129..h).contains(b)).count();
        assert!(asked_in_cover <= paying_blocks_in_cover, "a block with no encrypted output is not asked for");
        assert_eq!(encs(&run.log).first().map(|(s, _, _)| *s), Some(129), "the bucket of 64 starts at 129");
        logs.push(run.log);
    }
    assert!(logs[0] == logs[1] && logs[1] == logs[2], "stopped at 130, 150 and 190: one bucket of 64 (129 to 192)");
    // The default bucket: one wallet brought forward a block at a time reads at most 15 blocks again at every resume height from 1 to 299.
    let mut one = wallet_of("each-height", &me);
    for upto in 1..=TIP {
        let run = scan(&mut one, &w, Cfg::new().to(upto));
        assert!(run.report.cover_blocks <= 15, "resumed at {upto}: {}", run.report.cover_blocks);
    }
    assert_eq!(one.store.last_scanned_height(), TIP as u64);
}

/// The flag is given once, only to a command that scans, and its value is checked: the real binary, which refuses before it asks for a passphrase or opens a file.
/// Wrong behaviour this would let through: a flag that the last occurrence silently overrides, or one that `status` or `list` accepts and ignores.
#[test]
fn story_22_9_the_scan_bucket_flag_is_given_once_only_to_a_command_that_scans_and_checked() {
    use std::process::{Command, Stdio};
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_agc-wallet")).args(args).stdin(Stdio::null()).output().expect("the binary runs");
        (out.status.success(), String::from_utf8_lossy(&out.stderr).to_string() + &String::from_utf8_lossy(&out.stdout))
    };
    let (ok, said) = run(&["scan", "--scan-bucket", "64", "--scan-bucket", "64"]);
    assert!(!ok && said.contains("--scan-bucket given twice"), "{said}");
    for bad in ["0", "8", "17", "8208", "x", "-16"] {
        let (ok, said) = run(&["scan", "--scan-bucket", bad]);
        assert!(!ok && said.contains("--scan-bucket needs") && said.contains("16") && said.contains("8192") && said.contains("multiple of 16"), "{bad}: {said}");
        assert!(parse_scan_bucket(bad).is_err(), "{bad}");
    }
    assert_eq!((parse_scan_bucket("16"), parse_scan_bucket("64"), parse_scan_bucket("8192")), (Ok(16), Ok(64), Ok(8192)));
    for cmd in ["status", "list", "address", "create"] {
        let (ok, said) = run(&[cmd, "--scan-bucket", "64"]);
        assert!(!ok && said.contains("--scan-bucket applies only to scan, rescan, send and sweep"), "{cmd}: {said}");
    }
    // The four commands that scan take it: they get as far as their own first check (a node, an address), never the flag's refusal.
    for (cmd, first) in [("scan", "scan needs --node"), ("rescan", "rescan needs --node"), ("send", "send needs --to")] {
        let (ok, said) = run(&[cmd, "--scan-bucket", "64"]);
        assert!(!ok && said.contains(first) && !said.contains("applies only"), "{cmd}: {said}");
    }
    let (_, said) = run(&["--wallet", "/nonexistent/agc-22-9.agcw", "--passphrase-stdin", "sweep", "--scan-bucket", "64"]);
    assert!(!said.contains("applies only") && !said.contains("--scan-bucket needs") && !said.contains("given twice"), "{said}");
    let (_, usage) = run(&[]);
    assert!(usage.contains("--scan-bucket BLOCKS"), "{usage}");
    let line = scan_bucket_line(64);
    assert!(line.contains("multiple of 64") && line.contains("within 64 blocks") && line.contains("63 blocks again"), "{line}");
}

fn header_source(tip: u64, floor: Option<u64>, log: Log) -> GrpcChainSource {
    let wire: ScriptedWire = Box::new(move |path: &str, bytes: &[u8]| {
        log.lock().unwrap().push((path.to_string(), bytes.to_vec()));
        match path.rsplit('/').next().unwrap() {
            "GetAgcPublicNotes" => Ok(PublicNotesResp { tip_height: tip, tip_hash: vec![7; 32], max_range: 128, blocks: vec![], tip_note_root: vec![8; 32] }.encode_to_vec()),
            "GetAgcHeaderRange" => {
                let r = HdrReq::decode(bytes).unwrap();
                if let Some(f) = floor.filter(|f| r.start_height < *f) {
                    return Err(TransportError::Unreachable(format!("pruned below {f} ({})", tonic::Code::NotFound)));
                }
                let headers = (r.start_height..r.end_height.min(tip + 1)).map(|_| vec![0u8; wallet::evidence::STRIPPED_HEADER_BYTES]).collect();
                Ok(HdrResp { tip_height: tip, tip_hash: vec![7; 32], max_range: 128, headers }.encode_to_vec())
            },
            other => Err(TransportError::Unreachable(format!("{other} is not served ({})", tonic::Code::PermissionDenied))),
        }
    });
    GrpcChainSource::from_transport(GrpcTransport::scripted(wire))
}

/// A pruning node's floor inside the aligned window: the first request starts at the window, the second at the floor, and the header is read; a floor above the
/// height wanted is the node's answer that it has nothing of what is asked (unchanged), after one request. Wrong behaviour this would let through: an aligned start
/// below the floor that fails a scan the node could serve, or one that is asked again and again.
#[test]
fn story_22_9_a_header_window_below_a_pruning_nodes_floor_starts_at_the_floor() {
    let log: Log = Default::default();
    let mut src = header_source(200, Some(150), log.clone());
    src.tip().unwrap();
    assert!(matches!(src.block_header(160).unwrap(), HeaderAnswer::Header(_)));
    assert_eq!(hdrs(&log.lock().unwrap()), vec![(window_start(160, HEADER_WINDOW), 201), (150, 201)], "the window, refused below the floor; then the floor");
    // What the floor already said is not asked again: a block below it is unavailable at once, and the next one comes from the window read.
    assert!(matches!(src.block_header(140).unwrap(), HeaderAnswer::Unavailable(_)));
    assert!(matches!(src.block_header(170).unwrap(), HeaderAnswer::Header(_)));
    assert_eq!(hdrs(&log.lock().unwrap()).len(), 2);
    // A floor above the height wanted.
    let log: Log = Default::default();
    let mut src = header_source(200, Some(150), log.clone());
    src.tip().unwrap();
    assert!(matches!(src.block_header(140).unwrap(), HeaderAnswer::Unavailable(_)));
    assert_eq!(hdrs(&log.lock().unwrap()).len(), 1);
}

/// A node whose caps are under the windows (32 public notes, 4 blocks of pass 1) is read to the height wanted: pass 1 walks from the aligned start in pages, each
/// from the end of the one before, and the wallet ends in the state it ends in against a node with the usual caps. Wrong behaviour this would let through: a read that
/// stops at the first short page, or one that starts again from the aligned start for every block.
#[test]
fn story_22_9_a_node_whose_cap_is_below_the_window_is_read_to_the_height_wanted() {
    let (me, filler) = (seed(), keys_of(&seed()));
    let w = world(&keys_of(&me), &filler);
    let small = Cfg { upto: TIP, pub_cap: 32, enc_cap: 4 };
    let (capped, run) = second_scan(&me, &w, small, 0, 203);
    let (usual, _) = second_scan(&me, &w, Cfg::new(), 0, 203);
    let commitments = |s: &Store| {
        let mut c: Vec<Field> = s.notes().unwrap().iter().map(|n| n.commitment).collect();
        c.sort();
        c
    };
    assert_eq!(commitments(&capped.store), commitments(&usual.store));
    assert_eq!(capped.store.scanned_heights_desc(), usual.store.scanned_heights_desc());
    assert_eq!(capped.store.last_scanned_height(), TIP as u64);
    let starts: Vec<u64> = encs(&run.log).iter().take(4).map(|(s, _, _)| *s).collect();
    assert_eq!(starts, vec![193, 197, 201, 205], "from the aligned start of the window that holds 204, in pages of 4, each from the end of the one before");
    assert_eq!(publics(&run.log).into_iter().find(|(s, e)| s != e), Some((193, 225)), "the public window is the node's cap, aligned to it");
    assert_eq!(run.report.cover_blocks, 11);
}

/// The comments and the documents say what is true of the first request: the module doc of the scanner and the doc of the gRPC source name the bucket and the cover
/// read; rule 3 of `docs/wallet/wallet-ux.md` says "to within a bucket" and names the flag; the design row is "stated", not "not yet accepted"; and nothing says the scan hides
/// the height. Wrong behaviour this would let through: words that claim more (or less) than the code does.
#[test]
fn story_22_9_the_comments_and_the_docs_say_what_is_true_of_the_first_request() {
    let scan_rs = include_str!("../src/scan.rs");
    let grpc_rs = include_str!("../src/grpc.rs");
    let ux = include_str!("../../docs/wallet/wallet-ux.md");
    let design = include_str!("../../docs/design.md");
    let module_doc: String = scan_rs.lines().take_while(|l| l.starts_with("//!")).collect::<Vec<_>>().join("\n");
    assert!(!module_doc.contains("does depend on this wallet"), "the old sentence is gone");
    assert!(module_doc.contains("bucket") && module_doc.contains("COVER READ"), "the module doc names the bucket and the cover read");
    assert!(grpc_rs.contains("Story 22.9 (L12): every window is ALIGNED"), "the doc of the gRPC source says why its windows are aligned");
    let rule_3 = &ux[ux.find("3. **Nothing leaves the device").expect("rule 3")..ux.find("4. **Demurrage is never a fee").expect("rule 4")];
    assert!(rule_3.contains("to within a bucket") && rule_3.contains("--scan-bucket"), "{rule_3}");
    assert!(design.contains("stated, Story 22.9"), "the design row says it is stated");
    assert!(!design.contains("not yet accepted** (Story 22.9)") && !design.contains("not yet accepted (Story 22.9)"), "and no longer that it is not yet accepted");
    for (name, text) in [("scan.rs", scan_rs), ("grpc.rs", grpc_rs), ("wallet-ux.md", ux), ("design.md", design)] {
        assert!(!text.contains("hides the height"), "{name}");
    }
    // The constants the words rest on.
    assert_eq!((ENCRYPTED_WINDOW, PUBLIC_NOTES_WINDOW, HEADER_WINDOW), (16, 128, 128));
}

/// The alignment function: the start of the window of `span` blocks counted from block 1 that holds `height`. Wrong behaviour this would let through: an off-by-one
/// that starts a window at a multiple of the span from block 0.
#[test]
fn story_22_9_window_start_is_the_aligned_start_of_the_window_that_holds_the_height() {
    for (span, want) in [(128u64, [0u64, 1, 1, 1, 1, 1, 129, 897]), (16, [0, 1, 1, 1, 17, 113, 129, 993])] {
        for (height, want) in [0u64, 1, 2, 16, 17, 128, 129, 1_000].into_iter().zip(want) {
            assert_eq!(window_start(height, span), want, "height {height}, span {span}");
        }
    }
    assert_eq!((window_start(17, 1), window_start(5, 0)), (17, 5), "a span of 1 is the height itself, and 0 is read as 1");
    for span in [1u64, 8, 16, 128] {
        for h in 1..=3_000u64 {
            let s = window_start(h, span);
            assert!(s <= h && h < s + span && (s - 1) % span == 0, "height {h}, span {span}: {s}");
        }
    }
}

/// A prover that is never meant to prove: `send` is stopped after its scan, which is all this test reads.
struct NoProver;

impl wallet::plonk::prover::PlonkProve for NoProver {
    fn prove(&self, _: &wallet::plonk::prover::Witness) -> Result<wallet::plonk::prover::PlonkProof, wallet::send::SendError> {
        Err(wallet::send::SendError::Io("no prover in this test".into()))
    }
}

/// The fake node over a REAL loopback gRPC server (the library's own `scan_node_with` dials an address), recording every request by route name.
fn serve_chain(world: &Arc<World>, cfg: Cfg, log: Log) -> String {
    let wire = node_wire(world.clone(), cfg, log, None);
    stub::serve(Arc::new(move |name: &str, bytes: &[u8]| wire(name, bytes).map_err(|e| tonic::Status::permission_denied(format!("{e:?}")))))
}

fn first_starts(log: &Log) -> (Option<u64>, Option<u64>) {
    let l = log.lock().unwrap();
    let public = l.iter().filter(|(n, _)| n.ends_with("GetAgcPublicNotes")).map(|(_, b)| PublicNotesReq::decode(b.as_slice()).unwrap()).find(|r| r.start_height != r.end_height);
    let pass_one = l.iter().filter(|(n, _)| n.ends_with("GetAgcEncryptedOutputs")).map(|(_, b)| EncReq::decode(b.as_slice()).unwrap()).next();
    (public.map(|r| r.start_height), pass_one.map(|r| r.start_height))
}

/// `--scan-bucket` reaches the first request through the real plumbing: `route::scan_node_with`'s last argument, and the bucket a `GrpcTransport` carries into `send`'s own
/// scan. A wallet stopped at 150 asks first for block 129 (the 64-block bucket) and not for 145 (the 16-block one) nor 151; the control with no bucket asks for 145.
/// Wrong behaviour this would let through: `.with_scan_bucket(bucket)` dropped from `scan_node_with`, or `transport.scan_bucket()` replaced by 0 in the send route.
#[test]
fn story_22_9_a_scan_bucket_given_to_a_command_reaches_the_first_request() {
    let (me, filler) = (seed(), keys_of(&seed()));
    let keys = keys_of(&me);
    let w = world(&keys, &filler);
    let mainnet = agc_constants::Network::MainNet;
    let prefix_log: Log = Default::default();
    let prefix = serve_chain(&w, Cfg::new().to(150), prefix_log);
    let full_log: Log = Default::default();
    let full = serve_chain(&w, Cfg::new(), full_log.clone());
    let stopped_at_150 = |tag: &str| {
        let mut wal = wallet_of(tag, &me);
        route::scan_node_with(&prefix, false, mainnet, &mut wal.store, &keys, &mut wal.h, 0).expect("the prefix scan");
        assert_eq!(wal.store.last_scanned_height(), 150);
        full_log.lock().unwrap().clear();
        wal
    };
    // The control: no bucket, the 16-block one: block 145.
    let mut a = stopped_at_150("bucket-none");
    route::scan_node_with(&full, false, mainnet, &mut a.store, &keys, &mut a.h, 0).expect("the scan");
    assert_eq!(first_starts(&full_log), (Some(129), Some(145)), "no bucket: the public window is 129 (128 aligned), pass 1 starts at 145");
    // `scan_node_with` with a bucket of 64: pass 1 starts at 129.
    let mut b = stopped_at_150("bucket-scan");
    route::scan_node_with(&full, false, mainnet, &mut b.store, &keys, &mut b.h, 64).expect("the scan");
    assert_eq!(first_starts(&full_log), (Some(129), Some(129)), "bucket 64: pass 1 starts at 129, not 145 and not 151");
    // `send` takes the bucket from the transport it is given, and its own scan starts there; the send itself stops at the prover.
    let mut c = stopped_at_150("bucket-send");
    let transport = GrpcTransport::new(&full).unwrap().with_network(mainnet).with_scan_bucket(64);
    let outbox = route::outbox_dir(c.store.path());
    let recipient = keys_of(&seed()).pair_address().clone();
    let req = route::SendRequest { recipient, amount: 1, city: 7, network: mainnet, epoch: None, settings: Default::default() };
    let _ = route::send_through_node(&mut c.store, &mut c.h, &keys, &full, &transport, &req, &outbox, &NoProver, &NoProver);
    assert_eq!(first_starts(&full_log), (Some(129), Some(129)), "send: the scan it makes starts at the bucket the transport carries");
}
