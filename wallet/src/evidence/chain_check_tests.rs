//! Story 21.18: the chain a scan reads, played by a scripted node. The two tests the story names (`block_one_must_name_this_networks_genesis`,
//! `a_tip_from_beyond_the_future_limit_is_refused`) were run red on the old code with this file as it was then; the review added tests that use new items.
use super::{header_hash, network_byte, parse_stripped_header};
use crate::grpc::{GrpcChainSource, GrpcTransport, ScriptedWire};
use crate::hash::{Field, Hasher};
use crate::keys::Keys;
use crate::enc::ScanKey;
use crate::scan::{sync, ScanReport};
use crate::store::{Kdf, Store};
use crate::submit::TransportError;
use agc_constants::{agc_network_leaf, Network};
use prost::Message;
use std::time::{SystemTime, UNIX_EPOCH};

const NET: Network = Network::LocalNet;
/// LocalNet's future time limit as the node had it when this was written; a tip is dated well to each side of it.
const LIMIT: u64 = 540;

#[derive(Clone, PartialEq, Message)]
struct RangeReq {
    #[prost(uint64, tag = "1")]
    start: u64,
    #[prost(uint64, tag = "2")]
    end: u64,
}

#[derive(Clone, PartialEq, Message)]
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
}

#[derive(Clone, PartialEq, Message)]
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

#[derive(Clone, PartialEq, Message)]
struct EncBlock {
    #[prost(uint64, tag = "1")]
    height: u64,
    #[prost(bytes = "vec", tag = "2")]
    hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    first_index: u64,
    #[prost(uint32, tag = "4")]
    output_count: u32,
}

#[derive(Clone, PartialEq, Message)]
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

#[derive(Clone, PartialEq, Message)]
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

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

/// A network's genesis hash, from the repository's manifest.
fn genesis(name: &str) -> Field {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../genesis/MANIFEST.derived");
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("genesis/MANIFEST.derived could not be read at {path}: {e}"));
    let hex = text.lines().find_map(|l| l.strip_prefix(&format!("{name}.genesis_id = "))).expect("genesis/MANIFEST.derived names it").trim();
    std::array::from_fn(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
}

/// The root of a LocalNet tree that holds the network's first leaf and nothing else: no block below appends a leaf.
fn first_root() -> Field {
    let mut h = Hasher::new().unwrap();
    crate::tree::NoteTree::seeded(&mut h, &agc_network_leaf(NET)).unwrap().root(&mut h).unwrap()
}

#[derive(Clone)]
struct Block {
    hash: Field,
    prev: Field,
    header: Vec<u8>,
}

/// A chain of `blocks` empty blocks whose headers hash to their hashes on LocalNet. `parent` is what block 1 names; `note_root` what every header commits to.
fn chain(blocks: u64, parent: Field, note_root: Field, tip_time: u64) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut prev = parent;
    for height in 1..=blocks {
        let time = if height == blocks { tip_time } else { now() - 60 * (blocks - height) - 60 };
        let mut h = Vec::new();
        h.extend_from_slice(&0u16.to_le_bytes());
        h.extend_from_slice(&height.to_le_bytes());
        h.extend_from_slice(&prev);
        h.extend_from_slice(&time.to_le_bytes());
        h.extend_from_slice(&note_root);
        h.extend_from_slice(&[0x33; 32]); // body_root
        h.push(2);
        h.extend_from_slice(&[0x44; 32]); // H(pow_data)
        h.extend_from_slice(&height.to_le_bytes());
        let hash = header_hash(network_byte(NET), &parse_stripped_header(&h).expect("155 bytes"));
        out.push(Block { hash, prev, header: h });
        prev = hash;
    }
    out
}

/// How the node answers the header route.
#[derive(Clone, Copy, PartialEq)]
enum Headers {
    Served,
    /// A node from before the route.
    Absent,
    /// A pruning node: nothing below this height.
    PrunedBelow(u64),
    /// A node whose read budget stops after one header, however many were asked for.
    OneAtATime,
}

fn node(chain: Vec<Block>, headers: Headers) -> ScriptedWire {
    let root = first_root();
    Box::new(move |path: &str, bytes: &[u8]| {
        let tip = chain.len() as u64;
        let tip_hash = chain.last().unwrap().hash.to_vec();
        let name = path.rsplit('/').next().unwrap();
        let req = RangeReq::decode(bytes).unwrap_or_default();
        // The genesis is block 0 of the public and encrypted reads; its content is never asked about.
        let at = |h: u64| &chain[h as usize - 1];
        // The genesis (block 0) is served as a real node serves it (the close run of Story 21.18: a wallet that holds blocks reads from it to find
        // where its chain stands): its hash is what block 1 names, it lists no leaf (the network's first leaf, index 0, is counted by the end rule), and it names no parent.
        let genesis_hash = chain[0].prev;
        let range = req.start..req.end.min(tip + 1);
        Ok(match name {
            "GetAgcPublicNotes" => PubResp {
                tip_height: tip,
                tip_hash,
                max_range: 128,
                blocks: range
                    .map(|h| {
                        if h == 0 {
                            PubBlock { height: 0, hash: genesis_hash.to_vec(), prev_hash: vec![0; 32], epoch: crate::view::epoch_of_height(NET, 0), first_index: 0, output_count: 0 }
                        } else {
                            PubBlock { height: h, hash: at(h).hash.to_vec(), prev_hash: at(h).prev.to_vec(), epoch: crate::view::epoch_of_height(NET, h), first_index: 1, output_count: 0 }
                        }
                    })
                    .collect(),
                tip_note_root: root.to_vec(),
            }
            .encode_to_vec(),
            "GetAgcEncryptedOutputs" => {
                let blocks: Vec<EncBlock> = range
                    .map(|h| if h == 0 { EncBlock { height: 0, hash: genesis_hash.to_vec(), first_index: 0, output_count: 0 } } else { EncBlock { height: h, hash: at(h).hash.to_vec(), first_index: 1, output_count: 0 } })
                    .collect();
                let next_height = req.start + blocks.len() as u64;
                EncResp { tip_height: tip, tip_hash, max_range: 32, max_outputs: 1 << 20, blocks, next_height }.encode_to_vec()
            },
            "GetAgcHeaderRange" => match headers {
                Headers::Absent => return Err(TransportError::Unreachable(format!("unknown method ({})", tonic::Code::Unimplemented))),
                Headers::PrunedBelow(floor) if req.start < floor => {
                    return Err(TransportError::Unreachable(format!("pruned below {floor}: no header is served ({})", tonic::Code::NotFound)))
                },
                _ => {
                    let most = if headers == Headers::OneAtATime { 1 } else { usize::MAX };
                    HeaderResp { tip_height: tip, tip_hash, max_range: 128, headers: range.filter(|h| *h >= 1).take(most).map(|h| at(h).header.clone()).collect() }.encode_to_vec()
                },
            },
            other => return Err(TransportError::Unreachable(format!("unknown method {other} ({})", tonic::Code::Unimplemented))),
        })
    })
}

/// Scans `wire` into a fresh LocalNet wallet, told the node is on `network`: the outcome (the error's text) and the height the store reached.
fn scan(tag: &str, wire: ScriptedWire, network: Network) -> (Result<ScanReport, String>, u64) {
    let mut h = Hasher::new().unwrap();
    let (entropy, keys) = Keys::generate(NET, &mut h).unwrap();
    let dir = std::env::temp_dir().join(format!("agc-chain-check-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut store = Store::create(&dir.join("w.agcw"), "pw", Kdf::TESTING, &entropy, NET, keys.address(), true).unwrap();
    let key = ScanKey::from_keys(&keys).unwrap();
    let mut source = GrpcChainSource::from_transport(GrpcTransport::scripted(wire)).with_network(network);
    let r = sync(&mut store, &key, &mut source, &mut h).map_err(|e| e.error.to_string());
    let height = store.last_scanned_height();
    let _ = std::fs::remove_dir_all(&dir);
    (r, height)
}

fn honest() -> Vec<Block> {
    chain(4, genesis("localnet"), first_root(), now())
}

#[test]
fn block_one_must_name_this_networks_genesis() {
    // Another parent than this network's genesis: a chain consistent with itself in every other way, with the header route and without it.
    for (tag, headers) in [("genesis-other", Headers::Served), ("genesis-other-old", Headers::Absent)] {
        let (r, height) = scan(tag, node(chain(4, [0xAB; 32], first_root(), now()), headers), NET);
        let e = r.expect_err("block 1 names another parent than this network's genesis");
        assert!(e.contains("this node serves a chain whose genesis is not LocalNet's: check --network"), "{e}");
        assert_eq!(height, 0, "nothing was stored");
    }
    // The control: the same node, with this network's genesis as block 1's parent, is scanned to its tip, and says its tip's age and the check's limit.
    let (r, height) = scan("genesis-ok", node(honest(), Headers::Served), NET);
    let said = r.expect("an honest chain is scanned").messages().join("\n");
    assert_eq!(height, 4);
    assert!(said.contains("The newest block, 4, is dated"), "{said}");
    assert!(said.contains("No proof of work is checked"), "{said}");
}

#[test]
fn a_tip_from_beyond_the_future_limit_is_refused() {
    let g = genesis("localnet");
    let (r, height) = scan("future-in", node(chain(3, g, first_root(), now() + LIMIT - 60), Headers::Served), NET);
    r.expect("inside the limit is accepted");
    assert_eq!(height, 3);
    let (r, height) = scan("future-out", node(chain(3, g, first_root(), now() + LIMIT + 120), Headers::Served), NET);
    let e = r.expect_err("beyond the limit");
    assert!(e.contains("ahead of this device's clock") && e.contains("540 seconds"), "{e}");
    assert_eq!(height, 0, "refused before a block is read");
}

#[test]
fn story_21_18_a_node_without_the_header_route_is_scanned_as_before_and_said() {
    let (r, height) = scan("skew", node(honest(), Headers::Absent), NET);
    let report = r.expect("an older node is not an error");
    assert_eq!((height, report.blocks_scanned), (4, 4));
    let said = report.messages().join("\n");
    assert!(said.contains("The chain check was not possible") && said.contains("does not offer block headers"), "{said}");
    assert!(!said.contains("were checked against their headers") && !said.contains("The newest block"), "{said}");
}

#[test]
fn story_21_18_a_pruning_node_is_checked_from_its_floor_up_and_the_rest_is_said() {
    let (r, height) = scan("pruned", node(honest(), Headers::PrunedBelow(3)), NET);
    let said = r.expect("a pruning node is not an error").messages().join("\n");
    assert_eq!(height, 4);
    assert!(said.contains("keeps no header below block 3"), "{said}");
    assert!(said.contains("2 block(s) read by this scan were checked"), "{said}");
}

#[test]
fn story_21_18_a_note_root_the_leaves_do_not_give_is_refused_at_that_block() {
    let (r, height) = scan("root", node(chain(4, genesis("localnet"), [0x07; 32], now()), Headers::Served), NET);
    let e = r.expect_err("the header commits to another tree");
    assert!(e.contains("block 1") && e.contains("note_root"), "{e}");
    assert_eq!(height, 0, "nothing from the block was stored");
}

#[test]
fn story_21_18_a_header_that_is_not_the_blocks_is_refused() {
    // Block 2's header altered after the fact (its nonce): it no longer hashes to the block's hash, under any network.
    let mut altered = honest();
    *altered[1].header.last_mut().unwrap() ^= 1;
    let (r, height) = scan("altered", node(altered, Headers::Served), NET);
    let e = r.expect_err("not the block's header");
    assert!(e.contains("block 2") && e.contains("does not hash"), "{e}");
    assert_eq!(height, 1, "block 1 was checked and kept; nothing from block 2");
    // Block 3 served with another block's parent than the one its header hashes.
    let mut parent = honest();
    parent[2].prev = [0x09; 32];
    let (r, height) = scan("parent", node(parent, Headers::Served), NET);
    assert!(r.is_err(), "a parent that does not follow");
    assert!(height <= 2);
}

#[test]
fn story_21_18_the_wrong_network_is_said_as_such() {
    for (tag, headers) in [("wrongnet", Headers::Served), ("wrongnet-old", Headers::Absent)] {
        let (r, height) = scan(tag, node(honest(), headers), Network::TestNet);
        let e = r.expect_err("a LocalNet chain read as TestNet's");
        assert!(e.contains("this node serves a chain whose genesis is not TestNet's: check --network"), "{e}");
        assert_eq!(height, 0);
    }
}

/// A block's header changed at `offset` and its hash recomputed: a header that hashes to the block served, and says something else.
fn reheaded(block: &mut Block, offset: usize, bytes: &[u8]) {
    block.header[offset..offset + bytes.len()].copy_from_slice(bytes);
    block.hash = header_hash(network_byte(NET), &parse_stripped_header(&block.header).expect("155 bytes"));
}

// Offsets in the stripped form: version (2), height (8), parent (32), time (8), note_root (32).
const AT_HEIGHT: usize = 2;
const AT_PARENT: usize = 10;
const AT_NOTE_ROOT: usize = 50;

#[test]
fn story_21_18_a_header_that_hashes_to_the_block_and_disagrees_with_it_is_refused() {
    let mut parent = chain(3, genesis("localnet"), first_root(), now());
    reheaded(&mut parent[2], AT_PARENT, &[0x09; 32]);
    let (r, height) = scan("own-parent", node(parent, Headers::Served), NET);
    let e = r.expect_err("the header names another parent than the block served");
    assert!(e.contains("block 3") && e.contains("names a different parent"), "{e}");
    assert_eq!(height, 2);
    let mut other_height = chain(3, genesis("localnet"), first_root(), now());
    reheaded(&mut other_height[1], AT_HEIGHT, &9u64.to_le_bytes());
    // Block 2's hash changed with its header: the node serves block 3 naming the NEW hash, so the transport's own parent link holds and the
    // header check is what refuses (the close run of Story 21.18: this link was left stale and the transport refused first).
    other_height[2].prev = other_height[1].hash;
    let (r, height) = scan("own-height", node(other_height, Headers::Served), NET);
    let e = r.expect_err("the header is another height's");
    assert!(e.contains("block 2") && e.contains("for height 9"), "{e}");
    assert_eq!(height, 1);
}

/// Blocks stored with no header to hold them to leave the store when the first header read after them commits to another tree; after a block that WAS held
/// to its header, only the faulty block is refused.
#[test]
fn story_21_18_a_wrong_note_root_after_unchecked_blocks_forgets_what_no_root_checked() {
    for (tag, headers, kept) in [("unchecked-below", Headers::PrunedBelow(3), 0), ("checked-below", Headers::Served, 2)] {
        let mut c = chain(3, genesis("localnet"), first_root(), now());
        reheaded(&mut c[2], AT_NOTE_ROOT, &[0x07; 32]);
        let (r, height) = scan(tag, node(c, headers), NET);
        let e = r.expect_err("the header commits to another tree");
        assert!(e.contains("block 3") && e.contains("note_root"), "{e}");
        assert_eq!(e.contains("were forgotten too"), kept == 0, "{tag}: {e}");
        assert_eq!(height, kept, "{tag}");
    }
}

/// The chain moves between the read of a block and the read of its header: the scan reads again, at the tip (the first header read) and at a block (the
/// second).
#[test]
fn story_21_18_a_chain_that_moves_between_two_reads_is_read_again() {
    for moves_at in [1, 2] {
        let old = node(chain(4, genesis("localnet"), first_root(), now()), Headers::Served);
        let new = node(chain(5, genesis("localnet"), first_root(), now()), Headers::Served);
        let asked = std::sync::atomic::AtomicUsize::new(0);
        let wire: ScriptedWire = Box::new(move |path: &str, bytes: &[u8]| {
            use std::sync::atomic::Ordering::SeqCst;
            if path.ends_with("GetAgcHeaderRange") {
                asked.fetch_add(1, SeqCst);
            }
            if asked.load(SeqCst) >= moves_at {
                new(path, bytes)
            } else {
                old(path, bytes)
            }
        });
        let (r, height) = scan(&format!("moves-{moves_at}"), wire, NET);
        r.unwrap_or_else(|e| panic!("moved at header read {moves_at}: {e}"));
        assert_eq!(height, 5, "moved at header read {moves_at}");
    }
}

/// A wallet that already holds blocks, pointed at a chain of another genesis: refused before anything is forgotten.
#[test]
fn story_21_18_a_wallet_that_holds_blocks_forgets_none_for_a_chain_of_another_genesis() {
    let mut h = Hasher::new().unwrap();
    let (entropy, keys) = Keys::generate(NET, &mut h).unwrap();
    let dir = std::env::temp_dir().join(format!("agc-chain-check-{}-held", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut store = Store::create(&dir.join("w.agcw"), "pw", Kdf::TESTING, &entropy, NET, keys.address(), true).unwrap();
    let key = ScanKey::from_keys(&keys).unwrap();
    let mut source = GrpcChainSource::from_transport(GrpcTransport::scripted(node(honest(), Headers::Served))).with_network(NET);
    sync(&mut store, &key, &mut source, &mut h).map_err(|e| e.error.to_string()).expect("the honest chain first");
    let other = chain(4, [0xAB; 32], first_root(), now());
    let mut source = GrpcChainSource::from_transport(GrpcTransport::scripted(node(other, Headers::Served))).with_network(NET);
    let e = sync(&mut store, &key, &mut source, &mut h).expect_err("another genesis").error.to_string();
    assert!(e.contains("genesis is not LocalNet's"), "{e}");
    assert_eq!(store.last_scanned_height(), 4, "nothing was forgotten");
    let _ = std::fs::remove_dir_all(&dir);
}

/// What `status` says, and refuses, of a node's newest block.
#[test]
fn story_21_18_the_status_line_gives_the_age_and_refuses_a_future_tip_and_another_network() {
    let line = |wire: ScriptedWire, network: Network| crate::chain::tip_age_line(&GrpcTransport::scripted(wire).with_network(network), network);
    let said = line(node(honest(), Headers::Served), NET).expect("an honest tip");
    assert!(said.contains("The newest block, 4, is dated"), "{said}");
    let said = line(node(honest(), Headers::Absent), NET).expect("an older node is not an error");
    assert!(said.contains("could not be read") && said.contains("does not offer block headers"), "{said}");
    let future = chain(3, genesis("localnet"), first_root(), now() + LIMIT + 120);
    let e = line(node(future, Headers::Served), NET).expect_err("beyond the limit");
    assert!(e.contains("ahead of this device's clock"), "{e}");
    let e = line(node(honest(), Headers::Served), Network::TestNet).expect_err("another network");
    assert!(e.contains("genesis is not TestNet's: check --network"), "{e}");
}

/// A node may serve fewer headers than asked (its read budget): the wallet asks again from the next height and checks every block.
#[test]
fn story_21_18_a_short_header_page_is_asked_again_from_the_next_height() {
    let (r, height) = scan("short", node(honest(), Headers::OneAtATime), NET);
    let report = r.expect("a short page is not an error");
    assert_eq!((height, report.headers_checked, report.chain_unchecked), (4, 4, None));
}

/// `status` reads the tip and then its header: a chain that moved between the two is read again, and a header that is simply not the tip's is still refused.
#[test]
fn story_21_18_the_status_line_reads_again_when_the_chain_moves() {
    let old = node(honest(), Headers::Served);
    let new = node(chain(5, genesis("localnet"), first_root(), now()), Headers::Served);
    let moved = std::sync::atomic::AtomicBool::new(false);
    let wire: ScriptedWire = Box::new(move |path: &str, bytes: &[u8]| {
        use std::sync::atomic::Ordering::SeqCst;
        if path.ends_with("GetAgcHeaderRange") {
            moved.store(true, SeqCst);
        }
        if moved.load(SeqCst) {
            new(path, bytes)
        } else {
            old(path, bytes)
        }
    });
    let line = |wire: ScriptedWire| crate::chain::tip_age_line(&GrpcTransport::scripted(wire).with_network(NET), NET);
    let said = line(wire).expect("an honest node's chain moved");
    assert!(said.contains("The newest block, 5, is dated"), "{said}");
    let mut altered = honest();
    *altered[3].header.last_mut().unwrap() ^= 1;
    let e = line(node(altered, Headers::Served)).expect_err("not the tip's header, and the tip did not move");
    assert!(e.contains("does not hash"), "{e}");
}
