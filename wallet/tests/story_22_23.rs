//! Story 22.23 (D-836, package M-5): **an owner and a stranger send a node the same requests, under any answer the node gives** (a property test with a
//! red control). Run: `cargo test --release --locked --features test-esk story_22_23_ -- --test-threads=1` (from `wallet/`). `[CANDIDATE]`; nothing clears I-9.
//! WRITTEN in the no-test window, NOT RUN: the run is owed (an internal planning record (not published)).
//!
//! Three wallets of different seeds and different holdings scan one scripted chain of 40 blocks over a scripted transport (`GrpcTransport::scripted`: the real encoding
//! and the real checks on every answer, no socket): `owner_first` holds a note in the FIRST block, `owner_last` one in the LAST block, `stranger` holds nothing.
//! The node's answers are drawn from a seeded generator over honest and hostile cases, one draw per call, a pure function of (seed, call number): a lying tip, a frozen
//! tip, an empty block list, outputs left out, a refusal, an error, a truncated answer, a slow answer. [`SEEDS`] (256) seeds; each wallet scans twice per seed (the
//! second scan resumes from whatever the first stored, under another draw).
//!
//! The property: for every seed the SEQUENCE OF REQUESTS the node sees (route, then the request's bytes: block ranges, cursors, positions, sizes; in order, across both
//! scans) is identical for the three wallets. What is EXCLUDED, and why: (1) what the wallet does locally with an answer (its store, its report, whether the scan
//! succeeded): a node never sees it, and a scan that fails for an owner and not for a stranger is not a leak unless the requests differ; (2) timing (a scripted wire
//! has none; the wallet's deadlines are constants); (3) the PAYMENT's own bytes and a send's requests: a stranger holds no note and cannot send, and a payment's bytes
//! differ by design (the proof, the nullifier); `tests/story_22_5.rs` and `tests/route.rs` hold those cases. Nothing in a request is excluded.
//!
//! The RED CONTROL: a source that asks the node one extra thing only when its wallet is an owner ([`Leaky`]) is shown to FAIL the same comparison, so a green is not
//! vacuous.
use prost::Message;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use wallet::enc::ScanKey;
use wallet::grpc::{GrpcChainSource, GrpcTransport, ScriptedWire};
use wallet::hash::{Field, Hasher};
use wallet::keys::Keys;
use wallet::pair::{handshake, seal_change, seal_recipient};
use wallet::scan::{sync, BlockMeta, ChainSource, CompactOutput, FullOutput, HeaderAnswer, SourceError, Tip};
use wallet::store::{Kdf, Store};
use wallet::submit::TransportError;

// ---- the node's messages (field numbers from base_node.proto; the wire is the contract, not a shared type) --------------------------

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

// ---- a chain ---------------------------------------------------------------------------------------------------------------------

const TIP: usize = 40;
/// How many seeds the property is drawn over (the spec asks for at least 200).
const SEEDS: u64 = 256;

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

/// 40 blocks. `first` is paid in block 1, `last` in block 40, the filler pays itself in block 20; every other block is empty.
fn world(first: &Keys, last: &Keys, filler: &Keys) -> Arc<World> {
    let mut h = Hasher::new().unwrap();
    let mut blocks = vec![Blk { hash: [0; 32], prev: [0; 32], outs: vec![], nullifiers: vec![] }];
    for height in 1..=TIP {
        let outs = match height {
            1 => pair(&mut h, first, filler),
            20 => pair(&mut h, filler, filler),
            TIP => pair(&mut h, last, filler),
            _ => vec![],
        };
        let nullifiers = (0..outs.len() / 2)
            .map(|i| {
                let mut nf = [0x2E; 32];
                (nf[0], nf[1], nf[2], nf[3]) = (0x01, height as u8, 0, i as u8);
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

fn epoch_at(height: u64) -> u32 {
    wallet::view::epoch_of_height(agc_constants::Network::MainNet, height)
}

/// The node's honest answer to one request, from the first `upto + 1` blocks of `world`. `None`: a route the node does not serve (the header route).
fn honest(world: &World, upto: usize, name: &str, bytes: &[u8]) -> Option<Vec<u8>> {
    let (pub_cap, enc_cap) = (128u64, 32u64);
    let tip_height = upto as u64;
    let tip_hash = world.blocks[upto].hash;
    Some(match name {
        "GetAgcPublicNotes" => {
            let r = PublicNotesReq::decode(bytes).unwrap();
            let end = r.end_height.min(r.start_height + pub_cap).min(tip_height + 1);
            let blocks = (r.start_height..end)
                .map(|h| {
                    let b = &world.blocks[h as usize];
                    PublicBlock { height: h, hash: b.hash.to_vec(), prev_hash: b.prev.to_vec(), epoch: epoch_at(h), first_index: world.first_index(h), output_count: b.outs.len() as u32 }
                })
                .collect();
            PublicNotesResp { tip_height, tip_hash: tip_hash.to_vec(), max_range: pub_cap, blocks, tip_note_root: world.roots[upto].to_vec() }.encode_to_vec()
        },
        "GetAgcEncryptedOutputs" => {
            let r = EncReq::decode(bytes).unwrap();
            let end = r.end_height.min(r.start_height + enc_cap).min(tip_height + 1);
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
            EncResp { tip_height, tip_hash: tip_hash.to_vec(), max_range: enc_cap, max_outputs: 1 << 20, blocks, next_height: next }.encode_to_vec()
        },
        "GetAgcCiphertexts" => {
            let r = CtReq::decode(bytes).unwrap();
            let b = &world.blocks[(r.height as usize).min(upto)];
            CtResp {
                height: r.height,
                hash: b.hash.to_vec(),
                max_positions: 4_096,
                outputs: r.positions.iter().filter_map(|&p| b.outs.get(p as usize).map(|o| Ct { offset: p, commitment: o.commitment.to_vec(), ciphertext: o.ciphertext.to_vec() })).collect(),
            }
            .encode_to_vec()
        },
        _ => return None,
    })
}

// ---- the hostile node ------------------------------------------------------------------------------------------------------------

/// SplitMix64: a seeded generator in a dozen lines (the repository's property tests are seeded the same way; no property library is a dependency).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// What the node does with ONE call: a pure function of (seed, call number).
#[derive(Clone, Copy, Debug)]
enum Act {
    Honest,
    /// Answers as if its tip were `k` blocks lower (a stalled node).
    Frozen(usize),
    /// Says its tip is higher than it is, with a hash that is no block's.
    LyingTip(u64),
    /// Names no block (an empty list).
    EmptyBlocks,
    /// Keeps each block's count and drops its outputs (or the last ciphertext).
    OmitOutputs,
    Refusal,
    Error,
    /// The answer, cut in half.
    Truncated,
    Slow,
}

fn draw(seed: u64, call: u64) -> Act {
    let mut r = Rng(seed.wrapping_mul(0xD6E8_FEB8_6659_FD93) ^ call.wrapping_mul(0xA076_1D64_78BD_642F));
    match r.below(16) {
        0..=6 => Act::Honest,
        7 => Act::Frozen(1 + r.below(5) as usize),
        8 => Act::LyingTip(1 + r.below(3)),
        9 => Act::EmptyBlocks,
        10 => Act::OmitOutputs,
        11 => Act::Refusal,
        12 => Act::Error,
        13 => Act::Truncated,
        14 => Act::Slow,
        _ => Act::Honest,
    }
}

type Log = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

/// The scripted node. `seed`: `Some` plays the hostile draw, `None` plays an honest node. Every request's `(path, bytes)` is recorded BEFORE it is answered.
fn node_wire(world: Arc<World>, seed: Option<u64>, log: Log) -> ScriptedWire {
    let calls = AtomicUsize::new(0);
    Box::new(move |path: &str, bytes: &[u8]| {
        log.lock().unwrap().push((path.to_string(), bytes.to_vec()));
        let name = path.rsplit('/').next().unwrap();
        let call = calls.fetch_add(1, Ordering::Relaxed) as u64;
        let act = seed.map_or(Act::Honest, |s| draw(s, call));
        let upto = match act {
            Act::Frozen(k) => TIP.saturating_sub(k),
            _ => TIP,
        };
        let Some(mut answer) = honest(&world, upto, name, bytes) else {
            return Err(TransportError::Unreachable(format!("the fake node does not serve {name} ({})", tonic::Code::PermissionDenied)));
        };
        match act {
            Act::Honest | Act::Frozen(_) => {},
            Act::Slow => std::thread::sleep(std::time::Duration::from_millis(1)),
            Act::Refusal => return Err(TransportError::Unreachable(format!("refused ({})", tonic::Code::PermissionDenied))),
            Act::Error => return Err(TransportError::Unreachable(format!("the node failed ({})", tonic::Code::Unavailable))),
            Act::Truncated => answer.truncate(answer.len() / 2),
            Act::LyingTip(by) => match name {
                "GetAgcPublicNotes" => {
                    let mut m = PublicNotesResp::decode(answer.as_slice()).unwrap();
                    (m.tip_height, m.tip_hash[0]) = (m.tip_height + by, m.tip_hash[0] ^ 0xFF);
                    answer = m.encode_to_vec();
                },
                "GetAgcEncryptedOutputs" => {
                    let mut m = EncResp::decode(answer.as_slice()).unwrap();
                    (m.tip_height, m.tip_hash[0]) = (m.tip_height + by, m.tip_hash[0] ^ 0xFF);
                    answer = m.encode_to_vec();
                },
                _ => {},
            },
            Act::EmptyBlocks => match name {
                "GetAgcPublicNotes" => {
                    let mut m = PublicNotesResp::decode(answer.as_slice()).unwrap();
                    m.blocks.clear();
                    answer = m.encode_to_vec();
                },
                "GetAgcEncryptedOutputs" => {
                    let mut m = EncResp::decode(answer.as_slice()).unwrap();
                    m.blocks.clear();
                    answer = m.encode_to_vec();
                },
                "GetAgcCiphertexts" => {
                    let mut m = CtResp::decode(answer.as_slice()).unwrap();
                    m.outputs.clear();
                    answer = m.encode_to_vec();
                },
                _ => {},
            },
            Act::OmitOutputs => match name {
                "GetAgcEncryptedOutputs" => {
                    let mut m = EncResp::decode(answer.as_slice()).unwrap();
                    m.blocks.iter_mut().for_each(|b| b.outputs.clear());
                    answer = m.encode_to_vec();
                },
                "GetAgcCiphertexts" => {
                    let mut m = CtResp::decode(answer.as_slice()).unwrap();
                    m.outputs.pop();
                    answer = m.encode_to_vec();
                },
                _ => {},
            },
        }
        Ok(answer)
    })
}

// ---- wallets -----------------------------------------------------------------------------------------------------------------

struct Wallet {
    h: Hasher,
    key: ScanKey,
    store: Store,
    dir: std::path::PathBuf,
}

impl Drop for Wallet {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A wallet of the seed `entropy` (a fresh store each call; the keys differ by seed; the chain is read as MainNet's, as `tests/story_22_9.rs` does).
fn wallet_of(tag: &str, entropy: &[u8]) -> Wallet {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let mut h = Hasher::new().unwrap();
    let keys = Keys::from_entropy(entropy, agc_constants::Network::LocalNet, &mut h).unwrap();
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("agc-22-23-test-{}-{tag}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Store::create(&dir.join("w.agcw"), "pw", Kdf::TESTING, entropy, agc_constants::Network::LocalNet, keys.address(), true).unwrap();
    let key = ScanKey::from_keys(&keys).unwrap();
    Wallet { h, key, store, dir }
}

fn keys_of(entropy: &[u8]) -> Keys {
    let mut h = Hasher::new().unwrap();
    Keys::from_entropy(entropy, agc_constants::Network::LocalNet, &mut h).unwrap()
}

/// The source that asks the node ONE EXTRA thing, and only when its wallet is an owner: the red control. (`tip()` reads the node's tip, a request of its own.)
struct Leaky(GrpcChainSource, bool);

impl ChainSource for Leaky {
    fn tip(&mut self) -> Result<Tip, SourceError> {
        if self.1 {
            let _ = self.0.tip();
        }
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
    fn cover_from(&self, height: u64) -> u64 {
        self.0.cover_from(height)
    }
    fn served_by(&self) -> String {
        self.0.served_by()
    }
    fn tip_note_root(&mut self) -> Result<Option<Field>, SourceError> {
        self.0.tip_note_root()
    }
}

/// The requests a wallet of `entropy` sends over two scans of the chain, the second under the next draw of the seed. A scan that fails is not an error here: the
/// requests it sent before it failed are what the node saw. `leak`: `Some(is_owner)` plays the red control's source in place of the real one.
fn requests(tag: &str, entropy: &[u8], world: &Arc<World>, seed: Option<u64>, leak: Option<bool>) -> Vec<(String, Vec<u8>)> {
    requests_and_notes(tag, entropy, world, seed, leak).0
}

/// As `requests`, with the number of notes the wallet's store holds at the end (so a test can show an owner really found its note and a stranger none).
fn requests_and_notes(tag: &str, entropy: &[u8], world: &Arc<World>, seed: Option<u64>, leak: Option<bool>) -> (Vec<(String, Vec<u8>)>, usize) {
    let mut w = wallet_of(tag, entropy);
    let mut all: Vec<(String, Vec<u8>)> = Vec::new();
    for round in 0..2u64 {
        let log: Log = Default::default();
        let round_seed = seed.map(|s| s.wrapping_mul(2).wrapping_add(round));
        let source = GrpcChainSource::from_transport(GrpcTransport::scripted(node_wire(world.clone(), round_seed, log.clone())));
        let _ = match leak {
            None => sync(&mut w.store, &w.key, &mut source_of(source), &mut w.h).map(|_| ()),
            Some(owner) => sync(&mut w.store, &w.key, &mut Leaky(source, owner), &mut w.h).map(|_| ()),
        };
        all.push(("--- scan ---".to_string(), round.to_be_bytes().to_vec()));
        all.extend(log.lock().unwrap().iter().cloned());
    }
    let found = w.store.notes().map(|n| n.len()).unwrap_or(0);
    (all, found)
}

fn source_of(s: GrpcChainSource) -> GrpcChainSource {
    s
}

/// The index of the first request where the two sequences differ (a missing request counts), or `None` when they are equal.
fn first_difference(a: &[(String, Vec<u8>)], b: &[(String, Vec<u8>)]) -> Option<usize> {
    (0..a.len().max(b.len())).find(|&i| a.get(i) != b.get(i))
}

fn describe(seed: u64, who: &str, a: &[(String, Vec<u8>)], b: &[(String, Vec<u8>)], at: usize) -> String {
    let show = |x: Option<&(String, Vec<u8>)>| x.map_or("(no request)".to_string(), |(p, bytes)| format!("{} {}", p.rsplit('/').next().unwrap(), bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()));
    format!("seed {seed}: {who} and the stranger diverge at request {at} of {} / {}: {} versus {}", a.len(), b.len(), show(a.get(at)), show(b.get(at)))
}

fn actors() -> ([u8; 32], [u8; 32], [u8; 32], Arc<World>) {
    let (first, last, stranger) = ([0x11u8; 32], [0x22u8; 32], [0x33u8; 32]);
    let filler = keys_of(&[0x44u8; 32]);
    let w = world(&keys_of(&first), &keys_of(&last), &filler);
    (first, last, stranger, w)
}

// ---- the tests -----------------------------------------------------------------------------------------------------------------

/// THE PROPERTY. For 256 seeds of hostile answers (and for an honest node), a wallet with a note in the first block, a wallet with a note in the last block and a wallet
/// with nothing send the node the same requests, byte for byte, in order, over two scans.
/// Wrong behaviour this would let through: any request (a range, a cursor, a position list, an extra read, a skipped read) that depends on what the wallet owns, on any answer.
#[test]
fn story_22_23_an_owner_and_a_stranger_send_the_same_requests_under_any_answer() {
    let (first, last, stranger, w) = actors();
    let honest_stranger = requests("hs", &stranger, &w, None, None);
    assert!(honest_stranger.len() > 4, "the honest scan asked for nothing: the comparison would be vacuous");
    // The premise: the owners really hold a note after an honest scan and the stranger none (else "different holdings" would be untested).
    assert_eq!(requests_and_notes("hn", &stranger, &w, None, None).1, 0, "the stranger found a note");
    for (who, entropy) in [("owner_first", &first), ("owner_last", &last)] {
        let (r, found) = requests_and_notes(who, entropy, &w, None, None);
        assert!(found >= 1, "{who} found no note in an honest scan: the owner and the stranger would not differ in holdings");
        if let Some(at) = first_difference(&r, &honest_stranger) {
            panic!("{}", describe(u64::MAX, who, &r, &honest_stranger, at));
        }
    }
    let mut varied = std::collections::BTreeSet::new();
    for seed in 0..SEEDS {
        let s = requests("s", &stranger, &w, Some(seed), None);
        varied.insert(s.len());
        for (who, entropy) in [("owner_first", &first), ("owner_last", &last)] {
            let r = requests(who, entropy, &w, Some(seed), None);
            if let Some(at) = first_difference(&r, &s) {
                panic!("{}", describe(seed, who, &r, &s, at));
            }
        }
    }
    // The draws really change what the scan does (else the property would be the honest case 256 times).
    assert!(varied.len() >= 3, "the hostile answers changed the stranger's scan in only {} distinct ways", varied.len());
}

/// THE RED CONTROL. A source that asks one extra read only for an owner is told apart by the same comparison, against an honest node and against hostile ones; and the
/// same source with its wallet a stranger is not (so the comparison fails for the leak, not for the control's own plumbing).
/// Wrong behaviour this would let through: a comparison that cannot fail, which would make the property above green for any code.
#[test]
fn story_22_23_the_comparison_tells_a_leaking_source_apart_so_a_green_is_not_vacuous() {
    let (first, _last, stranger, w) = actors();
    let stranger_requests = requests("cs", &stranger, &w, None, Some(false));
    let leaking_owner = requests("co", &first, &w, None, Some(true));
    assert!(first_difference(&leaking_owner, &stranger_requests).is_some(), "an owner that asks one extra read was not told apart from a stranger");
    let quiet_owner = requests("cq", &first, &w, None, Some(false));
    assert_eq!(first_difference(&quiet_owner, &stranger_requests), None, "the control's own plumbing differs between an owner and a stranger");
    let mut caught = 0;
    for seed in 0..32u64 {
        let s = requests("cs", &stranger, &w, Some(seed), Some(false));
        let o = requests("co", &first, &w, Some(seed), Some(true));
        if first_difference(&o, &s).is_some() {
            caught += 1;
        }
    }
    assert!(caught >= 24, "the leak was seen under only {caught} of 32 hostile seeds");
}
