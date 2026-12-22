//! Story 22.10 (D-836, finding L15): **the time a scan takes does not show what the wallet found.** Run:
//! `cargo test --release --locked --features test-esk story_22_10_ -- --test-threads=1 --nocapture` (from `wallet/`). `[CANDIDATE]`; nothing clears I-9.
//!
//! The rig of `tests/story_22_9.rs`, copied (a shared module is not this story's): a fake node plays the reads of a scan over a SCRIPTED transport (the real
//! encoding and the real checks on every answer, no socket) and every request is recorded in a `Log`. A `Spy` around the gRPC source writes the points where the
//! wallet starts work on a block into the SAME `Log` (`spy:full_outputs` is the first call of `scan_encrypted`, `spy:block_leaves` the leaves read before it), so one
//! list holds the requests and the points where the processing of a block begins. What this story claims is about ORDER (a burst, then the blocks) and about what is
//! checked before any output is tried; it measures no wall-clock figure for a network (Story 22.21 does): test 1 prints the gaps between requests of this rig once,
//! `[MEASURED]` on this machine and never a network figure.
//!
//! The chain: a few blocks hold first payments (the wallet under test is paid in some, a stranger in the others); the node can serve the header route (with
//! the note root of each block, no work behind it) or none.
use prost::Message;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use wallet::enc::ScanKey;
use wallet::grpc::{max_encrypted_outputs, GrpcChainSource, GrpcTransport, ScriptedWire, ENCRYPTED_WINDOW, MAX_BLOCK_LEAVES};
use wallet::hash::{Field, Hasher};
use wallet::keys::Keys;
use wallet::pair::{handshake, seal_change, seal_recipient};
use wallet::scan::{sync, BlockMeta, ChainSource, CompactOutput, FullOutput, HeaderAnswer, ScanError, ScanFailed, ScanReport, SourceError, Tip};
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
const NET: agc_constants::Network = agc_constants::Network::MainNet;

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
    /// The 155 B stripped header the node serves for this block (empty for the genesis, which is never asked).
    header: Vec<u8>,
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
    fn tip(&self) -> usize {
        self.blocks.len() - 1
    }
    fn trailers(&self) -> usize {
        self.blocks.iter().flat_map(|b| &b.outs).filter(|o| o.trailer.is_some()).count()
    }
}

fn rand_seed() -> [u8; 32] {
    use rand::RngCore;
    let mut r = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut r);
    r
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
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

/// `tip` blocks. `plan(height)` lists the first payments of the block, `true` for one that pays `me`, `false` for one between strangers. Block hashes are the
/// hashes of the headers the node serves, each header holding the note root after its block (no work behind any of it).
fn build(me: &Keys, filler: &Keys, tip: usize, plan: &dyn Fn(usize) -> Vec<bool>) -> Arc<World> {
    let mut h = Hasher::new().unwrap();
    let mut blocks = vec![Blk { hash: [0; 32], prev: [0; 32], outs: vec![], nullifiers: vec![], header: vec![] }];
    let mut roots = Vec::new();
    let mut t = wallet::tree::NoteTree::new();
    t.apply_block(&mut h, 0, 0, &[agc_constants::agc_network_leaf(NET)], &[]).unwrap();
    roots.push(t.root(&mut h).unwrap());
    let tip_time = now() - 30;
    let mut first_index = 1u64;
    for height in 1..=tip {
        let mut outs = Vec::new();
        for to_me in plan(height) {
            outs.extend(if to_me { pair(&mut h, me, filler) } else { pair(&mut h, filler, filler) });
        }
        let nullifiers: Vec<Field> = (0..outs.len() / 2)
            .map(|i| {
                let mut nf = [0x2E; 32];
                (nf[0], nf[1], nf[2], nf[3]) = (0x01, (height % 251) as u8, (height / 251) as u8, i as u8);
                nf
            })
            .collect();
        let prev = if height == 1 { wallet::chain::genesis_id(NET) } else { blocks[height - 1].hash };
        let leaves: Vec<Field> = outs.iter().map(|o| o.commitment).collect();
        t.apply_block(&mut h, height as u64, first_index, &leaves, &[]).unwrap();
        let root = t.root(&mut h).unwrap();
        roots.push(root);
        // The 155 B stripped form: version, height, parent, time, note_root, body_root, algorithm, H(pow_data), nonce.
        let mut header = vec![0u8; 2];
        header.extend((height as u64).to_le_bytes());
        header.extend(prev);
        header.extend((tip_time - (tip - height) as u64 * 60).to_le_bytes());
        header.extend(root);
        header.extend([0x22; 32]);
        header.push(2);
        header.extend([0x44; 32]);
        header.extend(0u64.to_le_bytes());
        let hash = wallet::evidence::read_stripped_header(wallet::evidence::network_byte(NET), &header).expect("155 bytes").hash;
        first_index += outs.len() as u64;
        blocks.push(Blk { hash, prev, outs, nullifiers, header });
    }
    Arc::new(World { blocks, roots })
}

/// The 300-block world of Story 22.9: `me` is paid in blocks 10, 100, 195 and 210; blocks 30, 120, 198 and 200 hold payments between strangers.
fn std_world(me: &Keys, filler: &Keys) -> Arc<World> {
    build(me, filler, TIP, &|height| match height {
        10 | 100 | 195 | 210 => vec![true],
        30 | 120 | 198 | 200 => vec![false],
        _ => vec![],
    })
}

type Log = Arc<Mutex<Vec<(String, Vec<u8>)>>>;
type Clock = Arc<Mutex<Vec<Instant>>>;
/// A change to an answer before the wallet sees it: `(route name, request bytes, answer bytes) -> answer bytes`.
type Tamper = Arc<dyn Fn(&str, &[u8], Vec<u8>) -> Vec<u8> + Send + Sync>;

/// What the fake node is: how much of the chain it has (`upto`), the caps it says it serves, and whether it offers the header route.
#[derive(Clone, Copy)]
struct Cfg {
    upto: usize,
    pub_cap: u64,
    enc_cap: u64,
    headers: bool,
    /// How many headers one `GetAgcHeaderRange` answer holds, and the `max_range` the node says (the wallet's own window is 128).
    header_cap: u64,
}

impl Cfg {
    fn of(world: &World) -> Cfg {
        Cfg { upto: world.tip(), pub_cap: 128, enc_cap: 32, headers: false, header_cap: 128 }
    }
    fn to(self, upto: usize) -> Cfg {
        Cfg { upto, ..self }
    }
    fn headed(self) -> Cfg {
        Cfg { headers: true, ..self }
    }
}

fn epoch_at(height: u64) -> u32 {
    wallet::view::epoch_of_height(NET, height)
}

/// The fake node's wire: answers every read from blocks `0..=cfg.upto` of `world`, records `(path, request bytes)` (and, with a `clock`, the instant of each
/// request, in the same order), and offers the header route only when `cfg.headers` (else the wallet reads "not offered", once).
fn node_wire(world: Arc<World>, cfg: Cfg, log: Log, tamper: Option<Tamper>, clock: Option<Clock>) -> ScriptedWire {
    Box::new(move |path: &str, bytes: &[u8]| {
        if let Some(c) = &clock {
            c.lock().unwrap().push(Instant::now());
        }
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
            "GetAgcHeaderRange" if cfg.headers => {
                let r = HdrReq::decode(bytes).unwrap();
                let end = r.end_height.min(r.start_height + cfg.header_cap).min(tip_height + 1);
                let headers = (r.start_height..end).map(|h| world.blocks[h as usize].header.clone()).collect();
                HdrResp { tip_height, tip_hash: tip_hash.to_vec(), max_range: cfg.header_cap, headers }.encode_to_vec()
            },
            other => return Err(TransportError::Unreachable(format!("the fake node does not serve {other} ({})", tonic::Code::PermissionDenied))),
        };
        Ok(match &tamper {
            Some(t) => t(name, bytes, answer),
            None => answer,
        })
    })
}

// ---- the spy -----------------------------------------------------------------------------------------------------------------

/// The gRPC source with every `ChainSource` call forwarded. Before forwarding, `full_outputs` and `block_leaves` write `("spy:" + method, height as 8 bytes)` into
/// the SAME `Log` the transport writes, so one list holds the requests and the points where the wallet starts on a block: `spy:full_outputs` is the first call of
/// `scan_encrypted` (it is made only for a block with encrypted outputs), `spy:block_leaves` the leaves the scan reads, since Story 22.10 BEFORE any output is
/// tried. Wrong behaviour a test over this would let through: a request that waits on a block's work.
struct Spy {
    inner: GrpcChainSource,
    log: Log,
}

impl Spy {
    fn mark(&self, what: &str, height: u64) {
        self.log.lock().unwrap().push((format!("spy:{what}"), height.to_be_bytes().to_vec()));
    }
}

impl ChainSource for Spy {
    fn tip(&mut self) -> Result<Tip, SourceError> {
        self.inner.tip()
    }
    fn block_meta(&mut self, height: u64) -> Result<BlockMeta, SourceError> {
        self.inner.block_meta(height)
    }
    fn compact_outputs(&mut self, height: u64) -> Result<Vec<CompactOutput>, SourceError> {
        self.inner.compact_outputs(height)
    }
    fn full_outputs(&mut self, height: u64, positions: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        self.mark("full_outputs", height);
        self.inner.full_outputs(height, positions)
    }
    fn block_nullifiers(&mut self, height: u64) -> Result<Vec<Field>, SourceError> {
        self.inner.block_nullifiers(height)
    }
    fn public_notes(&mut self, height: u64) -> Result<Vec<wallet::scan::PublicNote>, SourceError> {
        self.inner.public_notes(height)
    }
    fn serves_encrypted_outputs(&self) -> bool {
        self.inner.serves_encrypted_outputs()
    }
    fn node_sync(&self) -> wallet::node_sync::NodeSync {
        self.inner.node_sync()
    }
    fn node_name(&self) -> String {
        self.inner.node_name()
    }
    fn serves_tree(&self) -> bool {
        self.inner.serves_tree()
    }
    fn read_block(&mut self, height: u64) -> Result<(), SourceError> {
        self.inner.read_block(height)
    }
    fn block_leaves(&mut self, height: u64) -> Result<Option<Vec<Field>>, SourceError> {
        self.mark("block_leaves", height);
        self.inner.block_leaves(height)
    }
    fn genesis_leaf(&self) -> Option<Field> {
        self.inner.genesis_leaf()
    }
    fn network(&self) -> agc_constants::Network {
        self.inner.network()
    }
    fn genesis_id(&self) -> Option<Field> {
        self.inner.genesis_id()
    }
    fn block_header(&mut self, height: u64) -> Result<HeaderAnswer, SourceError> {
        self.inner.block_header(height)
    }
    fn cover_from(&self, height: u64) -> u64 {
        self.inner.cover_from(height)
    }
    fn served_by(&self) -> String {
        self.inner.served_by()
    }
    fn tip_note_root(&mut self) -> Result<Option<Field>, SourceError> {
        self.inner.tip_note_root()
    }
}

// ---- wallets -----------------------------------------------------------------------------------------------------------------

struct Wallet {
    h: Hasher,
    key: ScanKey,
    store: Store,
}

/// A wallet of the seed `entropy`, on LocalNet (the keys differ by seed; the chain is read as MainNet's, as `tests/story_22_9.rs` does).
fn wallet_of(tag: &str, entropy: &[u8]) -> Wallet {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let mut h = Hasher::new().unwrap();
    let keys = Keys::from_entropy(entropy, agc_constants::Network::LocalNet, &mut h).unwrap();
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("agc-22-10-test-{}-{tag}-{n}", std::process::id()));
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

/// What a scan sent (requests and spy marks, in order), when each request was made, and what it reported or how it failed.
struct Run {
    log: Vec<(String, Vec<u8>)>,
    times: Vec<Instant>,
    outcome: Result<ScanReport, ScanFailed>,
}

impl Run {
    fn report(&self) -> &ScanReport {
        self.outcome.as_ref().unwrap_or_else(|e| panic!("the scan failed: {}", e.error))
    }
}

fn scan_run(w: &mut Wallet, world: &Arc<World>, cfg: Cfg, budget: Option<usize>, tamper: Option<Tamper>) -> Run {
    let log: Log = Default::default();
    let clock: Clock = Default::default();
    let mut inner = GrpcChainSource::from_transport(GrpcTransport::scripted(node_wire(world.clone(), cfg, log.clone(), tamper, Some(clock.clone()))));
    if let Some(b) = budget {
        inner = inner.with_burst_budget(b);
    }
    let mut spy = Spy { inner, log: log.clone() };
    let outcome = sync(&mut w.store, &w.key, &mut spy, &mut w.h);
    let log = log.lock().unwrap().clone();
    let times = clock.lock().unwrap().clone();
    Run { log, times, outcome }
}

fn scan(w: &mut Wallet, world: &Arc<World>, cfg: Cfg) -> Run {
    scan_run(w, world, cfg, None, None)
}

/// A wallet of `entropy` brought to the stored height `stop` by scanning a prefix of the chain, then the whole chain: the second scan's run.
fn second_scan(entropy: &[u8], world: &Arc<World>, cfg: Cfg, stop: usize) -> (Wallet, Run) {
    let mut w = wallet_of(&format!("stop{stop}"), entropy);
    scan(&mut w, world, cfg.to(stop)).report();
    assert_eq!(w.store.last_scanned_height(), stop as u64);
    let run = scan(&mut w, world, cfg);
    run.report();
    assert_eq!(w.store.last_scanned_height(), cfg.upto as u64);
    (w, run)
}

fn is_ct(entry: &(String, Vec<u8>)) -> bool {
    entry.0.ends_with("/GetAgcCiphertexts")
}
fn ct_height(entry: &(String, Vec<u8>)) -> u64 {
    CtReq::decode(entry.1.as_slice()).unwrap().height
}
fn is_mark(entry: &(String, Vec<u8>), what: &str) -> bool {
    entry.0 == format!("spy:{what}")
}
fn mark_height(entry: &(String, Vec<u8>)) -> u64 {
    u64::from_be_bytes(entry.1.as_slice().try_into().unwrap())
}
fn publics(log: &[(String, Vec<u8>)]) -> Vec<(u64, u64)> {
    log.iter().filter(|(p, _)| p.ends_with("/GetAgcPublicNotes")).map(|(_, b)| PublicNotesReq::decode(b.as_slice()).unwrap()).map(|r| (r.start_height, r.end_height)).filter(|(s, e)| s != e).collect()
}
fn without_leaf_marks(log: &[(String, Vec<u8>)]) -> Vec<(String, Vec<u8>)> {
    log.iter().filter(|e| !is_mark(e, "block_leaves")).cloned().collect()
}

/// Run lengths of the ciphertext requests, a run ending at each `spy:full_outputs` (a block's processing beginning): the sizes of the bursts, as the node sees them.
fn burst_sizes(log: &[(String, Vec<u8>)]) -> Vec<usize> {
    let (mut sizes, mut n) = (Vec::new(), 0usize);
    for e in log {
        if is_ct(e) {
            n += 1;
        } else if is_mark(e, "full_outputs") && n > 0 {
            sizes.push(n);
            n = 0;
        }
    }
    if n > 0 {
        sizes.push(n);
    }
    sizes
}

// ---- the tests -----------------------------------------------------------------------------------------------------------------

/// Every `GetAgcCiphertexts` request of a pass-1 window is sent before the first block of the window is processed (the first `spy:full_outputs` of the window), so no
/// request of the window waits on any block's work; the owner is paid in blocks 195 and 210 and the stranger in none. The test prints, once, the gap between
/// consecutive requests of this rig for the owner and for the stranger (a `std::time::Instant` taken inside the scripted wire): `[MEASURED]` on this machine, a rig and
/// not a network, asserted on nothing. Wrong behaviour this would let through: the ciphertexts asked block by block, between the processing of two blocks (the
/// behaviour before this story).
#[test]
fn story_22_10_a_windows_ciphertexts_are_asked_before_its_first_block_is_processed() {
    let (me, filler) = (seed(), keys_of(&seed()));
    let world = std_world(&keys_of(&me), &filler);
    let cfg = Cfg::of(&world);
    let mut owner = wallet_of("owner", &me);
    let mut stranger = wallet_of("stranger", &seed());
    let (a, b) = (scan(&mut owner, &world, cfg), scan(&mut stranger, &world, cfg));
    assert_eq!(a.report().found.len(), 4, "blocks 10, 100, 195 and 210");
    assert!(b.report().found.is_empty());
    let mut windows_checked = 0;
    for run in [&a, &b] {
        let mut seen: std::collections::BTreeSet<u64> = Default::default();
        let mut started: std::collections::BTreeSet<u64> = Default::default();
        for entry in &run.log {
            if is_ct(entry) {
                seen.insert(ct_height(entry));
            } else if is_mark(entry, "full_outputs") {
                let window = (mark_height(entry) - 1) / ENCRYPTED_WINDOW;
                if started.insert(window) {
                    // The first block of this window to be processed: every block of the window that has outputs has been asked for.
                    for h in window * ENCRYPTED_WINDOW + 1..=(window + 1) * ENCRYPTED_WINDOW {
                        if h as usize <= world.tip() && !world.blocks[h as usize].outs.is_empty() {
                            assert!(seen.contains(&h), "block {h}'s ciphertexts were not asked for before block {} of its window was processed", mark_height(entry));
                        }
                    }
                    windows_checked += 1;
                }
            }
        }
    }
    assert!(windows_checked >= 8, "{windows_checked} windows with payments were checked");
    // The one printed table: the gap, in microseconds, before each request of the scan, owner and stranger side by side.
    let gaps = |r: &Run| r.times.windows(2).map(|w| (w[1] - w[0]).as_micros()).collect::<Vec<_>>();
    let (ga, gb) = (gaps(&a), gaps(&b));
    println!("story_22_10 [MEASURED, this machine, a scripted rig and not a network]: gap before request i (us), owner | stranger");
    let transport_log: Vec<&(String, Vec<u8>)> = a.log.iter().filter(|e| !e.0.starts_with("spy:")).collect();
    for i in 0..ga.len().min(gb.len()) {
        println!("  {i:3} {:<22} {:>8} | {:>8}", transport_log[i + 1].0.rsplit('/').next().unwrap_or(""), ga[i], gb[i]);
    }
}

/// The whole `Log` of a scan (transport requests AND spy marks) of a wallet that holds notes in the chain and of one that holds none is identical in order and in
/// content, request by request. Wrong behaviour this would let through: any extra or missing request, or a changed order, that depends on what the wallet holds. (A
/// mutant that does extra WORK per match cannot change this log, which is why tests 1 and 9 exist beside it.)
#[test]
fn story_22_10_an_owner_and_a_stranger_send_the_same_requests_in_the_same_order_from_first_to_last() {
    let (me, filler) = (seed(), keys_of(&seed()));
    let world = std_world(&keys_of(&me), &filler);
    for cfg in [Cfg::of(&world), Cfg::of(&world).headed()] {
        let mut owner = wallet_of("owner", &me);
        let mut stranger = wallet_of("stranger", &seed());
        let (a, b) = (scan(&mut owner, &world, cfg), scan(&mut stranger, &world, cfg));
        assert_eq!(a.report().found.len(), 4);
        assert!(b.report().found.is_empty());
        assert!(a.log.len() > 300, "the log holds the requests and the marks");
        assert_eq!(a.log, b.log, "headers served: {}", cfg.headers);
    }
}

/// `with_burst_budget(40)` on blocks of 12 encrypted outputs: bursts of 3 blocks, never 4 (48 > 40), cut at the end of each 16-block pass-1 window (5 bursts of 3
/// and one of 1), the same for the owner and the stranger; a budget below one block still reads one whole block; with the default budget a window is one burst.
/// Wrong behaviour this would let through: a budget that is ignored (one burst of 16), one that cuts a block in two, or a cut that depends on what the wallet holds.
#[test]
fn story_22_10_a_burst_is_cut_at_the_output_budget_and_the_cut_is_a_function_of_the_chain() {
    let (me, filler) = (seed(), keys_of(&seed()));
    // 48 blocks of six first payments (12 encrypted outputs) each; the wallet under test is paid by the first payment of every seventh block.
    let world = build(&keys_of(&me), &filler, 48, &|height| (0..6).map(|i| height % 7 == 0 && i == 0).collect());
    let cfg = Cfg::of(&world);
    let sizes = |budget: Option<usize>, entropy: &[u8], tag: &str| {
        let mut w = wallet_of(tag, entropy);
        let run = scan_run(&mut w, &world, cfg, budget, None);
        assert_eq!(run.report().blocks_scanned, 48);
        burst_sizes(&run.log)
    };
    let window = [3, 3, 3, 3, 3, 1];
    let want: Vec<usize> = window.iter().chain(&window).chain(&window).copied().collect();
    assert_eq!(sizes(Some(40), &me, "b40-owner"), want, "bursts of 3, cut at the end of each window");
    assert_eq!(sizes(Some(40), &seed(), "b40-stranger"), want, "the same cut for a wallet that holds nothing");
    assert_eq!(sizes(Some(5), &me, "b5"), vec![1; 48], "a budget below one block still reads one whole block");
    assert_eq!(sizes(None, &me, "default"), vec![16, 16, 16], "the default budget: a window of 16 blocks is one burst");
}

/// A block whose leaves do not give the header's `note_root` is refused BEFORE any of its outputs is tried: the scan ends `BadSource` naming block 200 and
/// `note_root`, the log has no `spy:full_outputs` for 200, and nothing of 200 is stored. The same when block 200's outputs are sealed to the wallet's own address
/// (the case the epic fears). Wrong behaviour this would let through: the root compared after the trials (the order before this story), so a node's crafted block
/// is tried against the wallet's tags first and the answer timed.
#[test]
fn story_22_10_a_block_whose_leaves_do_not_give_the_headers_note_root_is_refused_before_any_output_is_tried() {
    let (me, filler) = (seed(), keys_of(&seed()));
    for to_me in [false, true] {
        let world = build(&keys_of(&me), &filler, 210, &|height| if height == 200 { vec![to_me] } else { vec![] });
        // The node serves the true commitment of every other output and a changed one for block 200's.
        let tamper: Tamper = Arc::new(|name: &str, request: &[u8], answer: Vec<u8>| {
            if name != "GetAgcCiphertexts" || CtReq::decode(request).unwrap().height != 200 {
                return answer;
            }
            let mut r = CtResp::decode(answer.as_slice()).unwrap();
            r.outputs[0].commitment[5] ^= 1;
            r.encode_to_vec()
        });
        let mut w = wallet_of("refused", &me);
        let run = scan_run(&mut w, &world, Cfg::of(&world).headed(), None, Some(tamper));
        let failed = run.outcome.as_ref().err().unwrap_or_else(|| panic!("a block whose leaves are not the header's was accepted (paid to the wallet: {to_me})"));
        let ScanError::BadSource(why) = &failed.error else { panic!("{:?}", failed.error) };
        assert!(why.contains("block 200") && why.contains("note_root"), "{why}");
        assert!(!run.log.iter().any(|e| is_mark(e, "full_outputs") && mark_height(e) == 200), "an output of block 200 was tried (paid to the wallet: {to_me})");
        assert!(run.log.iter().any(|e| is_mark(e, "block_leaves") && mark_height(e) == 200), "the leaves were read");
        assert_eq!(w.store.last_scanned_height(), 199, "nothing of block 200 was stored");
        assert_eq!(w.store.block_hash(200), None);
    }
}

/// With a node that serves no header route the root cannot be checked and the scan says so as before: it succeeds, `chain_unchecked` gives the reason, no header
/// is counted as checked, and the leaves are all the same read before any output is tried. Wrong behaviour this would let through: a root comparison claimed with no
/// header, or the leaves read after the trials when there is nothing to compare.
#[test]
fn story_22_10_without_a_header_the_root_cannot_be_checked_and_the_scan_says_so_as_before() {
    let (me, filler) = (seed(), keys_of(&seed()));
    let world = std_world(&keys_of(&me), &filler);
    let mut w = wallet_of("no-header", &me);
    let run = scan(&mut w, &world, Cfg::of(&world));
    let report = run.report();
    assert_eq!(report.found.len(), 4);
    assert!(report.chain_unchecked.is_some(), "the scan says the chain could not be checked");
    assert_eq!(report.headers_checked, 0, "no root was compared");
    for entry in run.log.iter().filter(|e| is_mark(e, "full_outputs")) {
        let h = mark_height(entry);
        let leaves_at = run.log.iter().position(|e| is_mark(e, "block_leaves") && mark_height(e) == h).expect("the leaves of the block were read");
        let tried_at = run.log.iter().position(|e| is_mark(e, "full_outputs") && mark_height(e) == h).unwrap();
        assert!(leaves_at < tried_at, "block {h}: the leaves are read before any output is tried, header or none");
    }
    // The same chain with its header route: every block is compared.
    let mut headed = wallet_of("headed", &me);
    let run = scan(&mut headed, &world, Cfg::of(&world).headed());
    assert_eq!(run.report().headers_checked, TIP as u64);
    assert_eq!(run.report().chain_unchecked, None);
}

/// A pass-1 page that lists more encrypted outputs for a block than the byte cap allows ends the scan with a protocol error naming the height and the count, before any
/// ciphertext is asked for; so does a block that lists more nullifiers than the cap allows. (The block joined across pages is in grpc.rs's
/// `story_22_10_a_block_joined_across_pages_past_the_byte_cap_is_refused`.) Wrong behaviour this would let through: a node that floods a candidate address with sealed
/// outputs beyond what a block can hold.
#[test]
fn story_22_10_a_page_of_more_encrypted_outputs_than_the_byte_cap_allows_is_refused_before_any_ciphertext_is_asked() {
    let (me, filler) = (seed(), keys_of(&seed()));
    let world = std_world(&keys_of(&me), &filler);
    let cfg = Cfg::of(&world);
    for (what, wanted) in [("outputs", format!("{}", max_encrypted_outputs() + 2)), ("nullifiers", format!("{}", wallet::grpc::max_nullifiers() + 1))] {
        let too_many_outputs = what == "outputs";
        let tamper: Tamper = Arc::new(move |name: &str, _: &[u8], answer: Vec<u8>| {
            if name != "GetAgcEncryptedOutputs" {
                return answer;
            }
            let mut r = EncResp::decode(answer.as_slice()).unwrap();
            let Some(b) = r.blocks.iter_mut().find(|b| b.height == 200) else { return answer };
            if too_many_outputs {
                let n = max_encrypted_outputs() + 2;
                b.output_count = n as u32;
                b.outputs = (0..n as u32).map(|offset| EncOutput { offset, tag: offset + 1, trailer: vec![] }).collect();
                b.nullifiers.clear();
            } else {
                b.outputs.clear();
                b.nullifiers = vec![vec![0x2E; 32]; wallet::grpc::max_nullifiers() + 1];
            }
            r.encode_to_vec()
        });
        // A wallet that stopped at 192 reads the window 193 to 208 at its first request, so the log of this scan holds no earlier ciphertext request.
        let mut w = wallet_of(what, &me);
        scan(&mut w, &world, cfg.to(192)).report();
        let run = scan_run(&mut w, &world, cfg, None, Some(tamper));
        let failed = run.outcome.as_ref().err().unwrap_or_else(|| panic!("a block with too many {what} was accepted"));
        let said = failed.error.to_string();
        assert!(said.contains("block 200") && said.contains(&wanted.to_string()) && said.contains("byte cap"), "{what}: {said}");
        assert!(!run.log.iter().any(is_ct), "{what}: a ciphertext was asked for");
        assert_eq!(w.store.last_scanned_height(), 192, "{what}: nothing of the window was stored");
    }
}

/// The widest block the cap allows is read: the figures are computed from the constants and equal 89,358 (one-input payments) and 84,626 (two-input), the numbers
/// Story 21.6's test pins. (The decoder's acceptance of such a page is in grpc.rs's `story_22_10_the_widest_block_the_cap_allows_is_read`.) Wrong behaviour this
/// would let through: a bound that is off by one or is a copy of a figure that the constants no longer give.
#[test]
fn story_22_10_the_widest_block_the_cap_allows_is_read() {
    let ceiling = phase1_math::BLOCK_CEILING_BYTES as usize;
    assert_eq!(max_encrypted_outputs(), 2 * (ceiling / wallet::pair_pay::WIRE_LEN));
    assert_eq!(max_encrypted_outputs(), 89_358);
    assert_eq!(wallet::grpc::max_nullifiers(), 2 * (ceiling / wallet::pair_pay::WIRE_LEN_TWO));
    assert_eq!(wallet::grpc::max_nullifiers(), 84_626);
    assert!(wallet::grpc::max_nullifiers() <= max_encrypted_outputs());
}

/// The encrypted bound is the byte cap and the total leaf bound stays: `max_encrypted_outputs()` is exactly `2 * (ceiling / WIRE_LEN)`; the flat 300,000 is at least
/// that and still bounds the TOTAL (a public leaf can be as short as 67 B, which the byte cap alone would let past 300,000). No test hard-codes a figure that the
/// constants give. (The refusal of an `output_count` above it is in grpc.rs's `story_22_10_the_encrypted_bound_is_the_byte_cap_and_the_total_leaf_bound_stays`.)
/// Wrong behaviour this would let through: the flat figure used for the encrypted outputs again, or lowered to the byte cap's figure for the total.
#[test]
fn story_22_10_the_encrypted_bound_is_the_byte_cap_and_the_total_leaf_bound_stays() {
    assert_eq!(max_encrypted_outputs(), 2 * (phase1_math::BLOCK_CEILING_BYTES as usize / wallet::pair_pay::WIRE_LEN));
    assert!(MAX_BLOCK_LEAVES as usize >= max_encrypted_outputs(), "the total bound is not below the encrypted bound");
    assert!((MAX_BLOCK_LEAVES as usize) > max_encrypted_outputs(), "the flat figure is the total's guard, and not the encrypted bound");
}

/// Over one chain the owner's and the stranger's scans do the same number of key agreements, and it is the number of handshake trailers in the chain, whatever
/// matched; `tag_matches`, which does depend on a match, differs. This is the fact DW-867 is closed on: since Story 24.7a pass 1 makes no key agreement per output and
/// none per tag survivor, and the one agreement (an ECDH and a decapsulation) is per trailer, done whether or not the trailer is this wallet's. Wrong behaviour this
/// would let through: an agreement that is skipped for a trailer that is not the wallet's (a cost, and so a time, that tells whose it is), or one added per match.
#[test]
fn story_22_10_the_scan_does_one_key_agreement_per_trailer_and_none_per_output_or_match() {
    let (me, filler) = (seed(), keys_of(&seed()));
    let world = std_world(&keys_of(&me), &filler);
    let cfg = Cfg::of(&world);
    let mut owner = wallet_of("owner", &me);
    let mut stranger = wallet_of("stranger", &seed());
    let (a, b) = (scan(&mut owner, &world, cfg), scan(&mut stranger, &world, cfg));
    let (sa, sb) = (&a.report().stats, &b.report().stats);
    assert_eq!(world.trailers(), 8, "eight first payments in the chain");
    assert_eq!(sa.ecdh, world.trailers(), "one agreement per trailer for the owner");
    assert_eq!(sb.ecdh, world.trailers(), "and the same for a wallet that holds nothing");
    assert!(sa.tag_matches > sb.tag_matches, "a match is a different counter: owner {} against stranger {}", sa.tag_matches, sb.tag_matches);
    assert_eq!(sb.tag_matches, 0);
    assert!(sa.outputs == sb.outputs && sa.outputs > world.trailers() * 2 - 1, "per output the work is a tag compare for both");
}

/// Wallets stopped at 203 and at 207 (Story 22.9's pair, one bucket 193 to 208) send identical whole logs for their second scan, the spy's marks included (the
/// `block_leaves` marks are left out of the comparison: the wallet stopped at 203 reads blocks 204 to 207 and the other does not, and they hold no outputs); and the
/// cover blocks' ciphertexts are in the first burst of the scan, before any `spy:full_outputs`. Wrong behaviour this would let through: a burst that starts at the
/// wallet's own resume height, or a cover that is read block by block between the processing of the others.
#[test]
fn story_22_10_resuming_inside_a_window_still_sends_the_same_burst() {
    let (me, filler) = (seed(), keys_of(&seed()));
    let world = std_world(&keys_of(&me), &filler);
    let cfg = Cfg::of(&world);
    let (_, a) = second_scan(&me, &world, cfg, 203);
    let (_, b) = second_scan(&me, &world, cfg, 207);
    assert_eq!(without_leaf_marks(&a.log), without_leaf_marks(&b.log), "stopped at 203 and at 207: the same requests and marks, in order");
    let first_processed = a.log.iter().position(|e| is_mark(e, "full_outputs")).expect("block 210 is processed");
    assert_eq!(mark_height(&a.log[first_processed]), 210);
    let asked_before: Vec<u64> = a.log[..first_processed].iter().filter(|e| is_ct(e)).map(ct_height).collect();
    assert_eq!(
        asked_before,
        vec![195, 198, 200, 210],
        "the cover blocks' ciphertexts (the bucket's three payments) are asked for before anything is processed, and so are the next window's, as one burst"
    );
}

/// A node whose pass-1 `max_range` is 4 (blocks come four at a time) and whose public-note window is 20 or 6 (a window start inside a pass-1 window, and inside a
/// run) is still read in bursts: every run of blocks one answer served is asked for before its first block is processed (the bursts are the answers' four blocks), no
/// public-note window is asked for twice and no ciphertext twice (the `keep_from` rule: a window that starts inside a run keeps the run's earlier blocks), and the
/// owner and the stranger send identical logs. Wrong behaviour this would let through: a public window that drops the run's earlier blocks, which are then asked
/// for again in the middle of the processing.
#[test]
fn story_22_10_a_node_whose_cap_is_below_the_window_still_gets_a_burst_per_run_of_blocks() {
    let (me, filler) = (seed(), keys_of(&seed()));
    // 40 blocks, a first payment in each, the wallet under test paid in some of them.
    let world = build(&keys_of(&me), &filler, 40, &|height| vec![height % 6 == 0]);
    for pub_cap in [20u64, 6] {
        let cfg = Cfg { enc_cap: 4, pub_cap, ..Cfg::of(&world) };
        let mut owner = wallet_of("small-owner", &me);
        let mut stranger = wallet_of("small-stranger", &seed());
        let (a, b) = (scan(&mut owner, &world, cfg), scan(&mut stranger, &world, cfg));
        assert_eq!(a.report().blocks_scanned, 40);
        assert_eq!(a.log, b.log, "public cap {pub_cap}: the owner and the stranger send identical logs");
        assert_eq!(burst_sizes(&a.log), vec![4; 10], "public cap {pub_cap}: a burst per answer of four blocks");
        let windows = publics(&a.log);
        let distinct: std::collections::BTreeSet<_> = windows.iter().collect();
        assert_eq!(windows.len(), distinct.len(), "public cap {pub_cap}: no public-note window is asked for twice: {windows:?}");
        let cts: Vec<u64> = a.log.iter().filter(|e| is_ct(e)).map(ct_height).collect();
        assert_eq!(cts, (1..=40).collect::<Vec<u64>>(), "public cap {pub_cap}: every block's ciphertexts once, in order");
    }
}

/// A node that serves headers in answers of 6 (a cap that is not a multiple of the 16-block burst, so a header window starts INSIDE a burst's run) on a headed chain:
/// the headers of a run are read with the rest of the burst, so no `GetAgcHeaderRange` request falls between the processing of two blocks of one burst (after
/// `spy:block_leaves` of a block that is not the last of its pass-1 window, which are the marks of a burst's blocks being processed); the only gap in which a header
/// request may fall is after a window's last block, where the next burst's own reads begin. The owner's and the stranger's logs are identical and every block's
/// header is checked. Wrong behaviour this would let through: a header window that replaces the run's earlier headers (`keep_from` missing in `block_header`), which
/// the scan then asks for again in the middle of processing a run.
#[test]
fn story_22_10_a_header_window_that_starts_inside_a_burst_adds_no_request_between_its_blocks() {
    let (me, filler) = (seed(), keys_of(&seed()));
    let world = std_world(&keys_of(&me), &filler);
    let cfg = Cfg { header_cap: 6, ..Cfg::of(&world).headed() };
    let mut owner = wallet_of("hdr-owner", &me);
    let mut stranger = wallet_of("hdr-stranger", &seed());
    let (a, b) = (scan(&mut owner, &world, cfg), scan(&mut stranger, &world, cfg));
    assert_eq!(a.report().headers_checked, TIP as u64, "every block was held to its header");
    assert_eq!(a.log, b.log, "the owner and the stranger send identical logs");
    let is_header = |e: &(String, Vec<u8>)| e.0.ends_with("/GetAgcHeaderRange");
    let asked = a.log.iter().filter(|e| is_header(e)).count();
    assert!(asked > TIP / 6, "the cap of 6 makes a header request every six blocks: {asked}");
    let mut processing: Option<u64> = None;
    for entry in &a.log {
        if is_mark(entry, "block_leaves") {
            processing = Some(mark_height(entry));
        } else if is_header(entry) {
            if let Some(h) = processing {
                assert_eq!(h % ENCRYPTED_WINDOW, 0, "a header request fell between the blocks of one burst, after block {h} was begun");
            }
        }
    }
}

/// A failure on a block AFTER the first of a burst's run ends the scan at that block, with the earlier blocks stored: the node answers block 200's ciphertexts with
/// another block's hash (block 200 is the eighth block of its window, 193 to 208, and holds a payment), so the burst that starts at 193 is cut before 200, blocks
/// 193 to 199 are processed and stored (the wallet is paid in 195), and the scan then fails at 200 naming it, in a burst of its own that asks again. Wrong behaviour
/// this would let through: the failure raised while block 193 is processed (nothing of the window stored), or a run that goes past the bad block.
#[test]
fn story_22_10_a_failure_on_a_later_block_of_a_burst_ends_the_scan_at_that_block_with_the_earlier_blocks_stored() {
    let (me, filler) = (seed(), keys_of(&seed()));
    let world = std_world(&keys_of(&me), &filler);
    let tamper: Tamper = Arc::new(|name: &str, request: &[u8], answer: Vec<u8>| {
        if name != "GetAgcCiphertexts" || CtReq::decode(request).unwrap().height != 200 {
            return answer;
        }
        let mut r = CtResp::decode(answer.as_slice()).unwrap();
        r.hash[0] ^= 1;
        r.encode_to_vec()
    });
    let mut w = wallet_of("later-block", &me);
    let run = scan_run(&mut w, &world, Cfg::of(&world), None, Some(tamper));
    let failed = run.outcome.as_ref().err().expect("block 200's ciphertexts came from another block");
    let said = failed.error.to_string();
    assert!(said.contains("block 200"), "{said}");
    assert_eq!(w.store.last_scanned_height(), 199, "the blocks before the bad one were stored");
    assert!(w.store.block_hash(199).is_some() && w.store.block_hash(200).is_none());
    let asked = run.log.iter().filter(|e| is_ct(e) && ct_height(e) == 200).count();
    assert_eq!(asked, 2, "once in the burst that was cut before it, and once in the burst of its own that failed");
    assert!(!run.log.iter().any(|e| is_mark(e, "full_outputs") && mark_height(e) == 200), "nothing of block 200 was tried");
}

/// The comments and the documents say what is true of timing: the module doc of the scanner no longer says "timing is not measured"; rule 3 of the wallet's
/// document says the gap between bursts is the residual; the design row says "stated, Story 22.10" and no longer "timing: **not yet accepted**"; nothing in the
/// Story 22.10 words says the scan "hides" anything or that the root check protects against a node that invents its headers. Wrong behaviour this would let through:
/// words that claim more (or less) than the code does.
#[test]
fn story_22_10_the_docs_and_comments_say_what_is_true_of_timing() {
    let scan_rs = include_str!("../src/scan.rs");
    let grpc_rs = include_str!("../src/grpc.rs");
    let ux = include_str!("../../docs/wallet/wallet-ux.md");
    let design = include_str!("../../docs/design.md");
    let module_doc: String = scan_rs.lines().take_while(|l| l.starts_with("//!")).collect::<Vec<_>>().join("\n");
    assert!(!module_doc.contains("timing is not measured"), "the old sentence is gone");
    assert!(module_doc.contains("Story 22.10") && module_doc.contains("burst") && module_doc.contains("BETWEEN two bursts"), "the module doc says what the burst does and what it leaves");
    assert!(grpc_rs.contains("a window is read as a BURST, then processed"), "the doc of the gRPC source says why a window is read together");
    let rule_3 = &ux[ux.find("3. **Nothing leaves the device").expect("rule 3")..ux.find("4. **Demurrage is never a fee").expect("rule 4")];
    assert!(rule_3.contains("between bursts") && rule_3.contains("the gap"), "{rule_3}");
    assert!(design.contains("stated, Story 22.10"), "the design row says it is stated");
    assert!(!design.contains("timing: **not yet accepted**"), "and no longer that it is not yet accepted");
    for (name, text) in [("scan.rs", scan_rs), ("grpc.rs", grpc_rs), ("wallet-ux.md", ux), ("design.md", design)] {
        for line in text.lines().filter(|l| l.contains("Story 22.10")) {
            assert!(!line.contains("hides") && !line.contains("protects against a node that invents"), "{name}: {line}");
        }
    }
}
