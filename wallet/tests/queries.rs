//! Story 16.9 (DW-522, DW-361): **what the wallet sends a node is a function of the chain, not of the wallet.** Run: `cargo test --release queries`
//! (from `wallet/`).
//!
//! A fake node plays the three reads a scan makes and the paged counter read over a SCRIPTED transport (`GrpcTransport::scripted`: the real encoding and
//! the real checks on every answer, no socket), and every request's path and protobuf bytes are recorded. Two wallets that hold different notes and chose
//! different cities scan the same blocks; the byte sequences they sent must be identical. A negative control (a wallet that asks only for its tag
//! survivors, as the wallet did before this story) is shown to FAIL the same comparison, so the comparison is able to fail.
//!
//! The node's messages are re-declared here, as the wallet re-declares them in `src/grpc.rs`: the wire is the contract, not a shared type.
use std::sync::{Arc, Mutex};
use wallet::enc::{note_r, ScanKey};
use wallet::grpc::{GrpcChainSource, GrpcTransport, ScriptedWire, CIPHERTEXT_BATCH, CITY_READ_ATTEMPTS};
use wallet::hash::{Field, Hasher};
use wallet::keys::Keys;
use wallet::pair::{handshake, seal_change, seal_recipient};
use wallet::scan::{sync, BlockMeta, ChainSource, CompactOutput, FullOutput, SourceError, Tip};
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
    /// Story 3.7: the tip's note root.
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
    /// Story 21.19: the block's nullifiers. (A wallet from before the field skips it.)
    #[prost(bytes = "vec", repeated, tag = "6")]
    nullifiers: Vec<Vec<u8>>,
}
#[derive(Clone, PartialEq, prost::Message)]
struct EncOutput {
    #[prost(uint32, tag = "1")]
    offset: u32,
    // Story 24.7a (D-904): field 2 (the epk) is reserved; the 4-byte view tag is field 3 (big-endian) and a first payment's 800 B handshake trailer field 4.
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
struct PagesReq {
    #[prost(uint32, tag = "1")]
    page: u32,
}
#[derive(Clone, PartialEq, prost::Message)]
struct PagesResp {
    #[prost(uint64, tag = "1")]
    tip_height: u64,
    #[prost(bytes = "vec", tag = "2")]
    tip_hash: Vec<u8>,
    #[prost(uint32, tag = "3")]
    total_cities: u32,
    #[prost(uint32, tag = "4")]
    page_size: u32,
    #[prost(uint32, tag = "5")]
    page: u32,
    #[prost(message, repeated, tag = "6")]
    cities: Vec<CityRow>,
}
#[derive(Clone, PartialEq, prost::Message)]
struct CityRow {
    #[prost(string, tag = "1")]
    demurrage_in: String,
    #[prost(string, tag = "2")]
    outflow: String,
    #[prost(string, tag = "3")]
    epoch_cap: String,
    #[prost(string, tag = "4")]
    claimed_in_epoch: String,
    #[prost(bool, tag = "5")]
    cap_open: bool,
    #[prost(uint32, tag = "6")]
    cap_epoch: u32,
    #[prost(string, tag = "7")]
    available: String,
}

use prost::Message;

// ---- a chain -----------------------------------------------------------------------------------------------------------------

/// One output as the chain holds it: its 4-byte tag, the handshake trailer a first payment carries on its slot 0 output, its commitment and its 40 B ciphertext.
/// `owner` and `r` are the test's own knowledge (whose note it is, and its blinding), never served.
#[derive(Clone)]
struct Out {
    tag: [u8; 4],
    trailer: Option<Vec<u8>>,
    commitment: Field,
    ciphertext: [u8; 40],
    owner: Field,
    r: Field,
}

#[derive(Clone)]
struct Blk {
    hash: Field,
    prev: Field,
    outs: Vec<Out>,
    /// Story 21.19: what the block's payments publish.
    nullifiers: Vec<Field>,
}

/// Blocks at heights 0.. (0 is the genesis: hash `[0; 32]`, no leaves). Every leaf is an encrypted output (no public notes), made in pairs as a payment's two
/// outputs are: slot 0 a first payment's recipient output, carrying a handshake, and slot 1 a change output.
#[derive(Clone)]
struct Chain {
    blocks: Vec<Blk>,
    /// Story 21.19: a node from before the nullifiers field, which lists none for any block.
    lists_no_nullifiers: bool,
}

impl Chain {
    fn new() -> Chain {
        Chain { blocks: vec![Blk { hash: [0; 32], prev: [0; 32], outs: vec![], nullifiers: vec![] }], lists_no_nullifiers: false }
    }
    /// A block of payments that spend nobody's notes here: one nullifier of a stranger's for each pair of outputs.
    fn push(&mut self, outs: Vec<Out>) {
        let height = self.blocks.len() as u8;
        let strangers = (0..outs.len() / 2)
            .map(|i| {
                let mut nf = [0x2E; 32];
                (nf[0], nf[1], nf[2], nf[3]) = (0x01, height, (i / 256) as u8, i as u8);
                nf
            })
            .collect();
        self.push_spending(outs, strangers);
    }
    /// A block of payments that publish `nullifiers`.
    fn push_spending(&mut self, outs: Vec<Out>, nullifiers: Vec<Field>) {
        let h = self.blocks.len() as u8;
        // Story 21.18: block 1 names the genesis of the network this chain is read as (MainNet's, the source's default).
        let prev = if self.blocks.len() == 1 { wallet::chain::genesis_id(agc_constants::Network::MainNet) } else { self.blocks.last().unwrap().hash };
        let mut hash = [h; 32];
        hash[0] = 0xB0;
        self.blocks.push(Blk { hash, prev, outs, nullifiers });
    }
    fn tip(&self) -> (u64, Field) {
        (self.blocks.len() as u64 - 1, self.blocks.last().unwrap().hash)
    }
    /// Story 16.38: leaf 0 is the network's first leaf (MainNet's: `GrpcChainSource::from_transport` defaults to it), so block 1 starts at leaf 1.
    fn first_index(&self, height: u64) -> u64 {
        1 + self.blocks[..height as usize].iter().map(|b| b.outs.len() as u64).sum::<u64>()
    }
}

/// The root of the note tree over every leaf of `chain`, as a node's header would carry it (the wallet's own `tree` module is the oracle here: its
/// own tests hold it to the hand fold).
fn chain_root(chain: &Chain) -> Field {
    let mut h = Hasher::new().unwrap();
    let mut t = wallet::tree::NoteTree::new();
    t.apply_block(&mut h, 0, 0, &[agc_constants::agc_network_leaf(agc_constants::Network::MainNet)], &[]).unwrap();
    for (i, b) in chain.blocks.iter().enumerate().skip(1) {
        let leaves: Vec<Field> = b.outs.iter().map(|o| o.commitment).collect();
        t.apply_block(&mut h, i as u64, chain.first_index(i as u64), &leaves, &[]).unwrap();
    }
    t.root(&mut h).unwrap()
}

/// A first payment's two outputs (D-848): slot 0 is the output of a handshake paying `to` (so `to`'s wallet finds it by the trailer), slot 1 the change of
/// `change_of`, sealed under that wallet's change secret (so it finds it with no handshake).
fn pair(h: &mut Hasher, to: &Keys, change_of: &Keys) -> Vec<Out> {
    let hs = handshake(to.pair_address()).unwrap();
    let (rs0, rs1) = (rand_seed(), rand_seed());
    let o0 = seal_recipient(h, &hs.pair_key, 0, &to.address().pk, 1_000_000, &rs0, 0).unwrap();
    let o1 = seal_change(h, change_of.pair_keys().change_secret(), &change_of.address().pk, 2_000_000, &rs1, 0).unwrap();
    vec![
        Out { tag: o0.tag, trailer: Some(hs.trailer.to_vec()), commitment: o0.commitment, ciphertext: o0.ciphertext, owner: to.address().pk, r: note_r(&rs0) },
        Out { tag: o1.tag, trailer: None, commitment: o1.commitment, ciphertext: o1.ciphertext, owner: change_of.address().pk, r: note_r(&rs1) },
    ]
}

fn rand_seed() -> [u8; 32] {
    use rand::RngCore;
    let mut r = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut r);
    r
}

type Log = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

/// The chain here is MainNet's: the epoch an honest node serves for block `height` (Story 21.1). Every block, and every sealed output, is in epoch 0.
fn epoch_at(height: u64) -> u32 {
    wallet::view::epoch_of_height(agc_constants::Network::MainNet, height)
}

/// The fake node's wire: answers every read from `chain`, and records `(path, request bytes)`.
fn node_wire(chain: Chain, log: Log) -> ScriptedWire {
    let root = chain_root(&chain);
    Box::new(move |path: &str, bytes: &[u8]| {
        log.lock().unwrap().push((path.to_string(), bytes.to_vec()));
        let (tip_height, tip_hash) = chain.tip();
        let name = path.rsplit('/').next().unwrap();
        let answer = match name {
            "GetAgcPublicNotes" => {
                let r = PublicNotesReq::decode(bytes).unwrap();
                let blocks = (r.start_height..r.end_height.min(tip_height + 1))
                    .map(|h| {
                        let b = &chain.blocks[h as usize];
                        PublicBlock { height: h, hash: b.hash.to_vec(), prev_hash: b.prev.to_vec(), epoch: epoch_at(h), first_index: chain.first_index(h), output_count: b.outs.len() as u32 }
                    })
                    .collect();
                PublicNotesResp { tip_height, tip_hash: tip_hash.to_vec(), max_range: 128, blocks, tip_note_root: root.to_vec() }.encode_to_vec()
            },
            "GetAgcEncryptedOutputs" => {
                let r = EncReq::decode(bytes).unwrap();
                let end = r.end_height.min(tip_height + 1);
                let blocks: Vec<EncBlock> = (r.start_height..end)
                    .map(|h| {
                        let b = &chain.blocks[h as usize];
                        EncBlock {
                            height: h,
                            hash: b.hash.to_vec(),
                            first_index: chain.first_index(h),
                            output_count: b.outs.len() as u32,
                            outputs: b.outs.iter().enumerate().map(|(i, o)| EncOutput { offset: i as u32, tag: u32::from_be_bytes(o.tag), trailer: o.trailer.clone().unwrap_or_default() }).collect(),
                            nullifiers: if chain.lists_no_nullifiers { vec![] } else { b.nullifiers.iter().map(|n| n.to_vec()).collect() },
                        }
                    })
                    .collect();
                let next = r.start_height + blocks.len() as u64;
                EncResp { tip_height, tip_hash: tip_hash.to_vec(), max_range: 32, max_outputs: 1 << 20, blocks, next_height: next }.encode_to_vec()
            },
            "GetAgcCiphertexts" => {
                let r = CtReq::decode(bytes).unwrap();
                let b = &chain.blocks[r.height as usize];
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
        Ok(answer)
    })
}

struct Wallet {
    h: Hasher,
    keys: Keys,
    key: ScanKey,
    store: Store,
}

fn wallet(tag: &str) -> Wallet {
    let mut h = Hasher::new().unwrap();
    let (entropy, keys) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    // A counter in the name: `tampered_scan` is called by several tests under one tag, and the test threads run at once (DW-1077).
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("agc-queries-test-{}-{tag}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Store::create(&dir.join("w.agcw"), "pw", Kdf::TESTING, &entropy, agc_constants::Network::LocalNet, keys.address(), true).unwrap();
    let key = ScanKey::from_keys(&keys).unwrap();
    Wallet { h, keys, key, store }
}

/// The chain every wallet scans: block 1 has 60 leaves, block 2 has NONE (a coinbase-only block as far as pass 2 is concerned), block 3 has 1,100 (more than
/// one request's chunk), block 4 has 8. `a` is paid in blocks 1 (a payment to it) and 3 (a change), `b` in blocks 3 (a payment) and 4 (a change); nobody else owns the rest.
fn chain_for(h: &mut Hasher, a: &Keys, b: &Keys, filler: &Keys) -> Chain {
    let mut c = Chain::new();
    let mut b1: Vec<Out> = (0..29).flat_map(|_| pair(h, filler, filler)).take(58).collect();
    b1.extend(pair(h, a, filler));
    c.push(b1);
    c.push(vec![]);
    // 1,100 leaves: a few real transactions repeated as filler (the repeats are the filler's, never owned), plus one to `b` and one to `a`.
    let seed: Vec<Vec<Out>> = (0..10).map(|_| pair(h, filler, filler)).collect();
    let mut b3: Vec<Out> = (0..548).flat_map(|i| seed[i % 10].clone()).collect();
    b3.extend(pair(h, b, filler));
    b3.extend(pair(h, filler, a));
    assert_eq!(b3.len(), 1_100);
    c.push(b3);
    let mut b4 = pair(h, filler, b);
    b4.extend((0..3).flat_map(|_| pair(h, filler, filler)));
    c.push(b4);
    c
}

/// Scans the whole chain as `w`, over the scripted wire, with a counter read for `city` first. Returns the request log and the commitments the wallet found.
fn run_wallet(w: &mut Wallet, chain: &Chain, city: u32) -> (Vec<(String, Vec<u8>)>, Vec<Field>) {
    let log: Log = Default::default();
    let counters = GrpcTransport::scripted(counters_wire(250, 100, log.clone(), |_, _| (7, [9; 32])));
    counters.city_counter(city).unwrap();
    let mut source = GrpcChainSource::from_transport(GrpcTransport::scripted(node_wire(chain.clone(), log.clone())));
    sync(&mut w.store, &w.key, &mut source, &mut w.h).unwrap();
    let found = w.store.notes().unwrap().iter().map(|n| n.commitment).collect();
    let l = log.lock().unwrap().clone();
    (l, found)
}

/// The fake node's paged counter read: `total` cities in pages of `size`; every page's tip comes from `tip(call number, page)`; city `c` has
/// `demurrage_in = 10 c + 1`.
fn counters_wire(total: u32, size: u32, log: Log, tip: impl Fn(usize, u32) -> (u64, [u8; 32]) + Send + Sync + 'static) -> ScriptedWire {
    Box::new(move |path: &str, bytes: &[u8]| {
        let call = {
            let mut l = log.lock().unwrap();
            l.push((path.to_string(), bytes.to_vec()));
            l.len() - 1
        };
        if !path.ends_with("/GetAgcCityCounters") {
            return Err(TransportError::Unreachable(format!("{path}: not served")));
        }
        let page = PagesReq::decode(bytes).unwrap().page;
        let (tip_height, tip_hash) = tip(call, page);
        let from = page * size;
        let to = (from + size).min(total);
        let cities = (from..to)
            .map(|c| CityRow {
                demurrage_in: (u128::from(c) * 10 + 1).to_string(),
                outflow: c.to_string(),
                epoch_cap: "100".into(),
                claimed_in_epoch: "7".into(),
                cap_open: true,
                cap_epoch: 4,
                available: "9".into(),
            })
            .collect();
        Ok(PagesResp { tip_height, tip_hash: tip_hash.to_vec(), total_cities: total, page_size: size, page, cities }.encode_to_vec())
    })
}

// ---- the tests ---------------------------------------------------------------------------------------------------------------

/// Two wallets, different keys, different held notes, different chosen cities: every byte they send over a counter read and a whole scan is the same.
#[test]
fn two_wallets_that_hold_and_chose_different_things_send_the_same_bytes() {
    let mut a = wallet("a");
    let mut b = wallet("b");
    let (_, filler) = Keys::generate(agc_constants::Network::LocalNet, &mut a.h).unwrap();
    let chain = chain_for(&mut a.h, &a.keys, &b.keys, &filler);

    let (log_a, found_a) = run_wallet(&mut a, &chain, 3);
    let (log_b, found_b) = run_wallet(&mut b, &chain, 249);

    // ⭐ Story 3.7: both scans ALSO built the wallet's own note tree from those same requests (no other request is in the log), and each tree was
    // checked against the node's root at the tip: every held note has a path that folds to the node's root.
    let node_root = chain_root(&chain);
    for w in [&mut a, &mut b] {
        assert_eq!(w.store.tree_verified_height(), Some(4), "the tree was checked at the tip");
        assert_eq!(w.store.tree_root(&mut w.h).unwrap(), Some(node_root));
        let notes = w.store.notes().unwrap();
        assert_eq!(notes.len(), 2);
        for n in &notes {
            let m = w.store.membership(&mut w.h, n.leaf_index.unwrap()).expect("a path for every held note");
            assert_eq!((m.root, m.path.len()), (node_root, wallet::send::TREE_DEPTH));
            assert_eq!(wallet::send::root_through(&mut w.h, &n.commitment, &m).unwrap(), node_root, "the note folds to the node's root");
        }
    }
    // They are different wallets: each found only its own notes (two each), and they differ.
    assert_eq!((found_a.len(), found_b.len()), (2, 2), "a was paid in blocks 1 and 3 (recipient, then change); b in blocks 3 and 4");
    assert!(found_a.iter().all(|c| !found_b.contains(c)));
    // ... and every request is the same, byte for byte, in the same order.
    assert_eq!(log_a, log_b, "the requests are a function of the chain");
    assert!(!log_a.is_empty());

    // What they asked: counter pages 0, 1, 2 (250 cities in pages of 100), never a city.
    let pages: Vec<u32> = log_a.iter().filter(|(p, _)| p.ends_with("/GetAgcCityCounters")).map(|(_, bytes)| PagesReq::decode(bytes.as_slice()).unwrap().page).collect();
    assert_eq!(pages, vec![0, 1, 2]);

    // Pass 2: every encrypted output of every block that has one, in leaf order, in chunks of at most the batch; nothing for the empty block 2.
    let asked: Vec<(u64, Vec<u32>)> = log_a
        .iter()
        .filter(|(p, _)| p.ends_with("/GetAgcCiphertexts"))
        .map(|(_, bytes)| {
            let r = CtReq::decode(bytes.as_slice()).unwrap();
            (r.height, r.positions)
        })
        .collect();
    let heights: Vec<u64> = asked.iter().map(|(h, _)| *h).collect();
    assert_eq!(heights, vec![1, 3, 3, 4], "block 2 has no encrypted output: no request; block 3 spans two chunks");
    for (h, n) in [(1u64, 60usize), (3, 1_100), (4, 8)] {
        let mut got: Vec<u32> = asked.iter().filter(|(x, _)| *x == h).flat_map(|(_, p)| p.clone()).collect();
        assert_eq!(got.len(), n, "block {h}: every encrypted output");
        assert!(got.windows(2).all(|w| w[0] + 1 == w[1]), "block {h}: in leaf order, with no gap");
        got.dedup();
        assert_eq!(got.len(), n);
    }
    assert!(asked.iter().all(|(_, p)| p.len() as u64 <= CIPHERTEXT_BATCH), "chunks of the batch at most");
    // The named route is never called.
    assert!(log_a.iter().all(|(p, _)| !p.ends_with("/GetAgcCityCounter")));
}

/// A wallet that asks only for its tag survivors, as the wallet did before Story 16.9: the comparison above catches it. (Its pass-1 data comes straight
/// from the chain here; only the pass-2 requests go over the wire.) ⭐ Since Story 24.7a the scan itself asks its source for EVERY encrypted output of a block
/// (the payee needs each ciphertext to find a repeat payment by its counter), so this source answers the scan whole, taking from the chain locally what it did not
/// ask the node for: what it SENDS is the wallet's survivors alone (the outputs whose `owner` is `me`), which is what differs between wallets.
struct SurvivorsOnly {
    chain: Chain,
    wire: GrpcTransport,
    /// The `pk` of the wallet this source belongs to: its notes are the survivors.
    me: Field,
}

impl ChainSource for SurvivorsOnly {
    fn genesis_leaf(&self) -> Option<Field> {
        Some(agc_constants::agc_network_leaf(agc_constants::Network::MainNet))
    }
    fn tip(&mut self) -> Result<Tip, SourceError> {
        let (height, hash) = self.chain.tip();
        Ok(Tip { height, hash })
    }
    fn block_meta(&mut self, height: u64) -> Result<BlockMeta, SourceError> {
        let b = &self.chain.blocks[height as usize];
        Ok(BlockMeta { height, hash: b.hash, prev_hash: b.prev, epoch: epoch_at(height), first_index: self.chain.first_index(height), output_count: b.outs.len() as u32 })
    }
    fn compact_outputs(&mut self, height: u64) -> Result<Vec<CompactOutput>, SourceError> {
        Ok(self.chain.blocks[height as usize]
            .outs
            .iter()
            .enumerate()
            .map(|(i, o)| CompactOutput { tag: o.tag, trailer: o.trailer.clone().map(|t| Box::new(t.try_into().expect("800 bytes"))), encrypted: true, slot: (i % 2) as u8 })
            .collect())
    }
    fn full_outputs(&mut self, height: u64, positions: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        let outs = &self.chain.blocks[height as usize].outs;
        let mine: Vec<u32> = positions.iter().copied().filter(|p| outs[*p as usize].owner == self.me).collect();
        // Only the survivors go over the wire.
        let mut served = if mine.is_empty() { Vec::new() } else { self.wire.ciphertexts(height, &mine).map_err(|e| SourceError(format!("{e:?}")))?.outputs }.into_iter();
        Ok(positions
            .iter()
            .map(|p| match outs[*p as usize].owner == self.me {
                true => served.next().expect("one answer for each position asked"),
                false => FullOutput { commitment: outs[*p as usize].commitment, ciphertext: outs[*p as usize].ciphertext },
            })
            .collect())
    }
}

#[test]
fn the_comparison_can_fail_a_wallet_that_asks_only_for_its_survivors_is_caught() {
    let mut a = wallet("ca");
    let mut b = wallet("cb");
    let (_, filler) = Keys::generate(agc_constants::Network::LocalNet, &mut a.h).unwrap();
    let chain = chain_for(&mut a.h, &a.keys, &b.keys, &filler);
    let mut logs = Vec::new();
    for w in [&mut a, &mut b] {
        let log: Log = Default::default();
        let me = w.keys.address().pk;
        let mut s = SurvivorsOnly { chain: chain.clone(), wire: GrpcTransport::scripted(node_wire(chain.clone(), log.clone())), me };
        sync(&mut w.store, &w.key, &mut s, &mut w.h).unwrap();
        logs.push(log.lock().unwrap().clone());
    }
    assert_ne!(logs[0], logs[1], "survivors differ between wallets, so their requests do: the equal-bytes assertion would FAIL for this wallet");
}

// ---- the counter read --------------------------------------------------------------------------------------------------------

fn counter_pages(log: &Log) -> Vec<u32> {
    log.lock().unwrap().iter().map(|(_, b)| PagesReq::decode(b.as_slice()).unwrap().page).collect()
}

#[test]
fn a_counter_read_asks_every_page_in_order_whichever_city_it_wants_and_picks_locally() {
    for city in [0u32, 3, 100, 249] {
        let log: Log = Default::default();
        let t = GrpcTransport::scripted(counters_wire(250, 100, log.clone(), |_, _| (7, [9; 32])));
        let c = t.city_counter(city).unwrap();
        assert_eq!((c.demurrage_in, c.outflow), (u128::from(city) * 10 + 1, u128::from(city)));
        let cap = c.cap.expect("the cap figures");
        assert_eq!((cap.epoch_cap, cap.claimed_in_epoch, cap.cap_epoch, cap.available), (100, 7, Some(4), 9));
        assert_eq!(counter_pages(&log), vec![0, 1, 2], "city {city}: every page, in order, never skipped when the city was already read");
        assert!(log.lock().unwrap().iter().all(|(p, _)| p.ends_with("/GetAgcCityCounters")));
    }
}

#[test]
fn a_city_off_the_roster_is_refused_by_the_local_pick_after_the_same_requests() {
    let log: Log = Default::default();
    let t = GrpcTransport::scripted(counters_wire(250, 100, log.clone(), |_, _| (7, [9; 32])));
    match t.city_counter(250) {
        Err(TransportError::Malformed(m)) => assert!(m.contains("250") && m.contains("roster"), "{m}"),
        other => panic!("expected the wallet's own refusal, got {other:?}"),
    }
    assert_eq!(counter_pages(&log), vec![0, 1, 2], "the node was asked for pages, never for the city");
}

#[test]
fn pages_that_disagree_about_the_tip_are_read_again_then_refused_never_stitched() {
    // The tip moves between page 0 and page 1 of the first attempt only: the read starts again and succeeds.
    let log: Log = Default::default();
    let t = GrpcTransport::scripted(counters_wire(250, 100, log.clone(), |call, _| if call == 1 { (8, [10; 32]) } else { (7, [9; 32]) }));
    assert_eq!(t.city_counter(5).unwrap().demurrage_in, 51);
    assert_eq!(counter_pages(&log), vec![0, 1, 0, 1, 2], "page 1 disagreed: the read began again from page 0");

    // A node that moves on every page: after the attempts allowed, an error, and no answer.
    let log: Log = Default::default();
    let t = GrpcTransport::scripted(counters_wire(250, 100, log.clone(), |call, _| (call as u64, [call as u8; 32])));
    match t.city_counter(5) {
        Err(TransportError::Protocol(m)) => assert!(m.contains("nothing was stitched"), "{m}"),
        other => panic!("expected a protocol error, got {other:?}"),
    }
    assert_eq!(counter_pages(&log).len(), 2 * CITY_READ_ATTEMPTS, "each attempt stops at the first disagreement");
}

#[test]
fn an_older_node_without_the_route_is_unreachable_and_the_named_route_is_never_tried() {
    let log: Log = Default::default();
    let l = log.clone();
    let t = GrpcTransport::scripted(Box::new(move |path: &str, bytes: &[u8]| {
        l.lock().unwrap().push((path.to_string(), bytes.to_vec()));
        Err(TransportError::Unreachable("method not found (UNIMPLEMENTED)".into()))
    }));
    assert!(matches!(t.city_counter(3), Err(TransportError::Unreachable(_))));
    let l = log.lock().unwrap();
    assert_eq!(l.len(), 1, "one request, and no fallback");
    assert!(l[0].0.ends_with("/GetAgcCityCounters"));
}

#[test]
fn malformed_pages_are_protocol_errors() {
    // The wrong page, a page with the wrong number of cities, and a node that claims an absurd roster.
    let bad: Vec<Box<dyn Fn(PagesResp) -> PagesResp + Send + Sync>> = vec![
        Box::new(|mut r| {
            r.page += 1;
            r
        }),
        Box::new(|mut r| {
            r.cities.pop();
            r
        }),
        Box::new(|mut r| {
            r.total_cities = u32::MAX;
            r
        }),
        Box::new(|mut r| {
            r.page_size = 0;
            r
        }),
        Box::new(|mut r| {
            r.tip_hash = vec![1; 31];
            r
        }),
        Box::new(|mut r| {
            r.cities[0].demurrage_in = "not a number".into();
            r
        }),
    ];
    for (i, f) in bad.into_iter().enumerate() {
        let inner = counters_wire(250, 100, Default::default(), |_, _| (7, [9; 32]));
        let t = GrpcTransport::scripted(Box::new(move |p: &str, b: &[u8]| {
            let r = PagesResp::decode(inner(p, b)?.as_slice()).unwrap();
            Ok(f(r).encode_to_vec())
        }));
        assert!(matches!(t.city_counter(0), Err(TransportError::Protocol(_))), "case {i}");
    }
}

// ---- the guard ---------------------------------------------------------------------------------------------------------------

/// No source line of the wallet or of `agc_pay` names the one-city route: a request that names a city tells the node which city the wallet cares about.
#[test]
fn nothing_in_the_wallet_or_agc_pay_calls_the_named_counter_route() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut files = vec![root.join("../node/applications/agc_node/examples/agc_pay.rs")];
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    walk(&root.join("src"), &mut files);
    assert!(files.len() > 5);
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        for (n, line) in text.lines().enumerate() {
            for bad in ["BaseNode/GetAgcCityCounter\"", "AgcCityCounterRequest", "get_agc_city_counter("] {
                assert!(!line.contains(bad), "{}:{}: names the one-city route ({bad})", f.display(), n + 1);
            }
            assert!(!line.split(|c: char| !c.is_alphanumeric() && c != '_').any(|w| w == "COUNTER"), "{}:{}: the old COUNTER path constant", f.display(), n + 1);
        }
    }
}

// ---- review patches: a hostile or broken pass-2 or counter answer -----------------------------------------------------------

/// Wraps the fake node's wire and lets `f` rewrite the answer to one path.
fn tamper(inner: ScriptedWire, path_end: &'static str, f: impl Fn(Vec<u8>) -> Vec<u8> + Send + Sync + 'static) -> ScriptedWire {
    Box::new(move |p: &str, b: &[u8]| {
        let a = inner(p, b)?;
        Ok(if p.ends_with(path_end) { f(a) } else { a })
    })
}

fn tampered_scan(f: impl Fn(Vec<u8>) -> Vec<u8> + Send + Sync + 'static) -> (Result<(), String>, usize) {
    let mut a = wallet("t");
    let (_, filler) = Keys::generate(agc_constants::Network::LocalNet, &mut a.h).unwrap();
    let chain = chain_for(&mut a.h, &a.keys, &filler, &filler);
    let wire = tamper(node_wire(chain, Default::default()), "/GetAgcCiphertexts", f);
    let mut source = GrpcChainSource::from_transport(GrpcTransport::scripted(wire));
    let r = sync(&mut a.store, &a.key, &mut source, &mut a.h).map(|_| ()).map_err(|e| e.error.to_string());
    (r, a.store.notes().unwrap().len())
}

#[test]
fn a_pass_two_answer_for_another_block_is_refused_and_nothing_is_stored() {
    let (r, notes) = tampered_scan(|bytes| {
        let mut m = CtResp::decode(bytes.as_slice()).unwrap();
        m.hash[0] ^= 1;
        m.encode_to_vec()
    });
    assert!(r.unwrap_err().contains("changed under the scan"));
    assert_eq!(notes, 0);
}

#[test]
fn a_short_pass_two_answer_is_refused_and_nothing_is_stored() {
    let (r, notes) = tampered_scan(|bytes| {
        let mut m = CtResp::decode(bytes.as_slice()).unwrap();
        m.outputs.pop();
        m.encode_to_vec()
    });
    assert!(r.is_err());
    assert_eq!(notes, 0);
}

#[test]
fn counter_pages_that_total_fewer_cities_than_the_node_said_are_refused() {
    // Page 2 claims a smaller roster than pages 0 and 1: the pages disagree, and a read that ends short of `total_cities` is a protocol error too.
    let inner = counters_wire(250, 100, Default::default(), |_, _| (7, [9; 32]));
    let t = GrpcTransport::scripted(Box::new(move |p: &str, b: &[u8]| {
        let mut r = PagesResp::decode(inner(p, b)?.as_slice()).unwrap();
        if r.page == 2 {
            r.total_cities = 200;
            r.cities.truncate(0);
        }
        Ok(r.encode_to_vec())
    }));
    assert!(matches!(t.city_counter(0), Err(TransportError::Protocol(_))));
}


// ---- Story 3.7: the root check, through the real source over the scripted wire -------------------------------------------------

/// A node that predates the root: the scan is refused, with the reason, before a block is read, and nothing is stored.
#[test]
fn a_node_that_serves_no_note_root_is_refused_as_too_old_to_spend_against() {
    let mut a = wallet("old");
    let (_, filler) = Keys::generate(agc_constants::Network::LocalNet, &mut a.h).unwrap();
    let chain = chain_for(&mut a.h, &a.keys, &filler, &filler);
    let log: Log = Default::default();
    let wire = tamper(node_wire(chain, log.clone()), "/GetAgcPublicNotes", |bytes| {
        let mut m = PublicNotesResp::decode(bytes.as_slice()).unwrap();
        m.tip_note_root.clear();
        m.encode_to_vec()
    });
    let mut source = GrpcChainSource::from_transport(GrpcTransport::scripted(wire));
    let e = sync(&mut a.store, &a.key, &mut source, &mut a.h).expect_err("an older node is refused");
    assert!(e.error.to_string().contains("too old to spend against"), "{}", e.error);
    assert_eq!((a.store.last_scanned_height(), a.store.notes().unwrap().len(), a.store.has_tree()), (0, 0, false));
    assert_eq!(log.lock().unwrap().len(), 1, "refused at the tip read: no block was asked for");
}

/// A node that serves a leaf commitment the chain does not hold (here: one filler leaf of block 3 altered, served consistently by pass 2): the wallet's root
/// differs from the node's, the scan fails naming the tip block, and NOTHING from the scan is stored: not the notes of the blocks before it either.
#[test]
fn a_leaf_the_chain_does_not_hold_fails_the_root_check_and_stores_nothing() {
    let mut a = wallet("lie");
    let (_, filler) = Keys::generate(agc_constants::Network::LocalNet, &mut a.h).unwrap();
    let chain = chain_for(&mut a.h, &a.keys, &filler, &filler);
    let wire = tamper(node_wire(chain, Default::default()), "/GetAgcCiphertexts", |bytes| {
        let mut m = CtResp::decode(bytes.as_slice()).unwrap();
        // Block 3 only (it is the block asked in chunks of 1,024 and 76): change the commitment of the first position of its first chunk.
        if m.height == 3 && m.outputs[0].offset == 0 {
            m.outputs[0].commitment[31] ^= 1;
        }
        m.encode_to_vec()
    });
    let mut source = GrpcChainSource::from_transport(GrpcTransport::scripted(wire));
    let e = sync(&mut a.store, &a.key, &mut source, &mut a.h).expect_err("the roots differ");
    match &e.error {
        wallet::scan::ScanError::TreeMismatch { height, rolled_back_to } => assert_eq!((*height, *rolled_back_to), (4, 0)),
        other => panic!("expected the root check to fail, got {other}"),
    }
    assert!(e.error.to_string().contains("block 4"), "names the block: {}", e.error);
    assert_eq!((a.store.last_scanned_height(), a.store.notes().unwrap().len(), a.store.has_tree()), (0, 0, false), "nothing was stored");
    assert!(e.partial.found.is_empty(), "and nothing is reported as found");
}

// ---- Story 21.19 (D-835): a note's spend is learned from the chain -----------------------------------------------------------
//
// These two use nothing of the wallet that it did not have before the story, so they compile on the old code and fail on their assertions there.

/// Scans `chain` into `w`'s store over the real gRPC reads, and returns the paths asked for.
fn scan_over_the_wire(w: &mut Wallet, chain: Chain) -> (Result<(), String>, Vec<String>) {
    let log: Log = Default::default();
    let mut source = GrpcChainSource::from_transport(GrpcTransport::scripted(node_wire(chain, log.clone())));
    let r = sync(&mut w.store, &w.key, &mut source, &mut w.h).map(|_| ()).map_err(|e| e.to_string());
    let paths = log.lock().unwrap().iter().map(|(p, _)| p.rsplit('/').next().unwrap().to_string()).collect();
    (r, paths)
}

fn unspent(w: &mut Wallet) -> Vec<Field> {
    let sk = *w.keys.spend_key();
    let mut v: Vec<Field> = w.store.unspent_notes(&mut w.h, &sk).unwrap().iter().map(|n| n.commitment).collect();
    v.sort();
    v
}

fn sorted(mut v: Vec<Field>) -> Vec<Field> {
    v.sort();
    v
}

/// Block 1 pays `w` two notes. Blocks up to `quiet` hold nothing. The next block is the payment that spent the first note (made on a device that is now
/// lost) and returns change to `w`. Returns the chain with the spent note, the kept one and the change.
fn spent_before_the_restore(w: &mut Wallet, quiet: usize) -> (Chain, Field, Field, Field) {
    let (_, filler) = Keys::generate(agc_constants::Network::LocalNet, &mut w.h).unwrap();
    let mut c = Chain::new();
    // Two payments to `w` from a payer that is not `w` (the change slot is the payer's).
    let (first, second) = (pair(&mut w.h, &w.keys, &filler), pair(&mut w.h, &w.keys, &filler));
    let (spent, spent_r, kept) = (first[0].commitment, first[0].r, second[0].commitment);
    c.push([first, second].concat());
    for _ in 0..quiet {
        c.push(vec![]);
    }
    // The payment that spent `spent`: it pays someone else and returns the change to `w`, sealed under `w`'s own change secret (no handshake needed to find it).
    let payment = pair(&mut w.h, &filler, &w.keys);
    let change = payment[1].commitment;
    let nullifier = w.h.nullifier(w.keys.spend_key(), &spent, &spent_r).unwrap();
    c.push_spending(payment, vec![nullifier]);
    (c, spent, kept, change)
}

/// ⭐ **Story 21.19, the acceptance test (I/O row N1; finding T6, DW-865).** A wallet restored from its seed has no payment file and no record of what was
/// spent. The block that spent its note lists the note's nullifier in the pass-1 read the scan already makes, so the spent note is not counted. The scan
/// asks the node by the same three reads as before.
#[test]
fn a_restored_wallet_does_not_count_a_note_spent_before_the_restore() {
    let mut w = wallet("restored");
    let (chain, spent, kept, change) = spent_before_the_restore(&mut w, 0);
    let (r, paths) = scan_over_the_wire(&mut w, chain);
    r.expect("the restore's scan");
    let held = sorted(w.store.notes().unwrap().iter().map(|n| n.commitment).collect());
    assert_eq!(held, sorted(vec![spent, kept, change]), "control: the scan found all three notes, the spent one among them");
    assert_eq!(unspent(&mut w), sorted(vec![kept, change]), "the note spent before the restore is not counted");
    // Story 21.18: the header read is asked too (a range, naming nothing of the wallet's); the spends come from the same three reads as before.
    let reads = ["GetAgcPublicNotes", "GetAgcEncryptedOutputs", "GetAgcCiphertexts", "GetAgcHeaderRange"];
    assert!(paths.iter().all(|p| reads.contains(&p.as_str())), "no other route: {paths:?}");
}

/// ⭐ **I/O row N4: a node from before the field lists no nullifier, and that is never read as "no coin was spent".** The wallet has its note from a current
/// node. An older node then serves the rest: a block with no payment is scanned (it spends nothing, whoever serves it), and at the first block that holds
/// payments the scan stops, names the node and the block, takes nothing from it and says what the balance now is. CONTROL: the current node then finishes
/// the scan and the note is seen spent.
#[test]
fn story_21_19_a_node_that_serves_no_nullifiers_is_not_read_as_nothing_spent() {
    let mut w = wallet("old-node");
    let (chain, spent, kept, change) = spent_before_the_restore(&mut w, 1);
    let first_block = Chain { blocks: chain.blocks[..2].to_vec(), lists_no_nullifiers: false };
    scan_over_the_wire(&mut w, first_block).0.expect("block 1, from a current node");
    assert_eq!(unspent(&mut w), sorted(vec![spent, kept]));
    let old = Chain { lists_no_nullifiers: true, ..chain.clone() };
    let why = scan_over_the_wire(&mut w, old.clone()).0.expect_err("block 3 holds payments and the node lists no nullifier for it");
    assert!(why.contains("Your node") && why.contains("did not say which coins were spent in block 3"), "it names the node and the block: {why}");
    assert!(why.contains("does not read that as \"no coin was spent\"") && why.contains("may still be counted"), "{why}");
    assert_eq!(w.store.last_scanned_height(), 2, "the block with no payment was read; nothing of block 3 was");
    assert!(!w.store.notes().unwrap().iter().any(|n| n.commitment == change), "block 3's change is not taken either");
    assert!(w.store.spent_nullifiers().is_empty());
    // A wallet restored against the old node takes nothing from the first block that holds payments, so it counts no coin as unspent on that node's word.
    let mut again = wallet("old-node-restore");
    let (chain_again, ..) = spent_before_the_restore(&mut again, 0);
    let why = scan_over_the_wire(&mut again, Chain { lists_no_nullifiers: true, ..chain_again }).0.expect_err("block 1 holds payments");
    assert!(why.contains("did not say which coins were spent in block 1"), "{why}");
    assert!(again.store.notes().unwrap().is_empty() && again.store.last_scanned_height() == 0);
    // Control.
    scan_over_the_wire(&mut w, chain).0.expect("a current node");
    assert_eq!(unspent(&mut w), sorted(vec![kept, change]));
}
