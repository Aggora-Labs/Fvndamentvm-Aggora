// Copyright 2026. The AggoraCoin Project
//
// Story 3.3c: **two wallets against one live node.** The REAL wallet crate (`wallet/`, a dev-dependency here and nowhere else: the
// wallet imports nothing from node/) builds and proves pair-key PLONK payments (751 B, 1,551 B with a handshake trailer; 793 and 1,593 B for two inputs: Story 24.7a) through the pinned `agc_prover` (Story 14.8; these tests are `#[ignore]`d unless the
// prover assets exist, and the `prover` CI job runs them); the REAL node side runs in
// process: `BaseNodeGrpcServer` served over a TCP socket by tonic, the AGC engine on its host thread with its real mempool, the real
// `PaymentValidator` (the committed verification key, the proof verified) and the real RandomX/merge-mining check on every block. A
// payment reaches the node only through the wallet's `GrpcTransport` and `SubmitAgcPayment`; a block reaches it only through
// `SubmitAgcBlock`, as `agc_miner` does it (canned Monero template, localnet difficulty 1).
//
// What it shows, in order: A (who mined the coins) pays B; the node accepts, holds it pending, and a block carries it; B's scanner
// finds the note; A's scanner finds A's change and A can spend it; the city's public counter moved by EXACTLY `owed`; a second
// payment of the same note is refused with the node's own reason, verbatim, and the wallet's store stays consistent; an unreachable
// node leaves the payment on disk; and `confirm` with the shipped transport forgets nothing short of the 1,440-block floor (720 at 120 s), while a
// transport relaxed to depth 2 for this test forgets it at depth 2. (No reorg is driven here: depth is shown, not a reorg survived.)
//
// ⭐ **Story 3.7 (DW-267): no test source, mirror or hand-added note is in the SENDER's path any more.** Both wallets read the node only through its
// routes (`GrpcChainSource`), A's coinbase notes are FOUND by that scan (not added by hand), and every payment is built from the wallet's OWN
// note tree (`Store::membership`: the frontier and the paths the scan kept, checked against the node's `tip_note_root`). The mirror below, a tree the
// test rebuilds from the kept blocks with the wallet's own Poseidon2 and checks block by block against the node's `note_root`, remains only as the
// test's INDEPENDENT check of what the routes serve and of the wallet's tree: if either disagreed with it, a proof built from the wallet's path
// would not verify against the node's root. Two-input payments (Story 14.8a) are covered in the same run.
// ⛔ `[CANDIDATE]`: the circuit is not audited (I-9).
use std::{
    collections::HashMap,
    net::SocketAddr,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use minotari_app_grpc::tari_rpc::{self, base_node_client::BaseNodeClient, base_node_server::BaseNodeServer};
use tari_core::{
    blocks::agc_block::AgcBlock,
    chain_storage::chain_model_driver::ChainModelDriver,
};
use wallet::{
    enc::{ScanKey, CT_LEN},
    pair::TRAILER_LEN,
    pair_state::Payer,
    plonk::prover::{Circuit, PinnedProver},
    grpc::{GrpcChainSource, GrpcTransport, PUBLIC_NOTES_WINDOW},
    hash::{from_u64, tag, Field, Hasher},
    keys::Keys,
    note::Note,
    scan::{self, BlockMeta, ChainSource, CompactOutput, FullOutput, SourceError, Tip},
    pair_pay::{BuiltPlonk, WIRE_LEN_TWO_FIRST},
    route,
    send::{build_payment, BuiltPayment, Membership, TREE_DEPTH},
    store::{Kdf, Store},
    submit::{self, confirm, Confirmation, SubmitError},
};

use tari_core::consensus::BaseNodeConsensusManager;

use super::base_node_grpc_server::tests::{fixture, fixture_in, rules, Fixture, NET};
use crate::{
    grpc::agc_blocks::{merge_mining_hash_of, with_pow_data, TEMPLATE_HEADER_BYTES},
    grpc_method::GrpcMethod,
    miner_pow::{build_pow, MoneroTemplate},
};

/// Story 16.38: a scanning source for these LocalNet nodes: it seeds the wallet's tree with LocalNet's first leaf (compiled in, never the node's word).
fn local_source(node: &str) -> GrpcChainSource {
    GrpcChainSource::new(node).unwrap().with_network(agc_constants::Network::LocalNet)
}

/// ⭐ **Story 16.38 (DW-1024): the wallet's compiled-in first leaves ARE the node's derivations.** The wallet takes a network's first note-tree leaf from `agc_constants`
/// (never from its node) and the node derives it from the genesis (`network_leaf`); a literal that drifted from the derivation would make every wallet of that network build a tree
/// that matches no node. No toolchain needed: this runs everywhere.

/// The text of an archived payment's record. Since Story 21.11 the wallet SEALS a record under the wallet's local key (`archive::file_with_record`), so
/// a record is opened with that key, the way the wallet reads it; a plain record (no key) is read as it is.
fn archived_record(file: &std::path::Path, store: &wallet::store::Store) -> String {
    let bytes = std::fs::read(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    if !wallet::seal::is_sealed(&bytes) {
        return String::from_utf8(bytes).expect("a plain record is text");
    }
    let key = store.local_key().expect("the wallet's local key");
    String::from_utf8(key.open(&bytes).expect("the sealed record opens under the wallet's key")).expect("a record is text")
}

#[test]
fn story_16_38_the_wallets_compiled_in_first_leaves_are_the_nodes_derivations() {
    use tari_common::configuration::Network;
    let mut seen = Vec::new();
    for (node, wallet) in [
        (Network::MainNet, agc_constants::Network::MainNet),
        (Network::TestNet, agc_constants::Network::TestNet),
        (Network::LocalNet, agc_constants::Network::LocalNet),
    ] {
        let derived = tari_core::blocks::genesis_block::network_leaf(node);
        assert_eq!(agc_constants::agc_network_leaf(wallet), derived, "{node}: the wallet's constant is the node's derivation (regenerate genesis/MANIFEST.derived and constants/src/lib.rs together)");
        assert_ne!(derived, [0u8; 32]);
        seen.push(derived);
    }
    assert!(seen[0] != seen[1] && seen[0] != seen[2] && seen[1] != seen[2], "three networks, three leaves");
}

const COIN: u64 = 1_000_000_000;
/// Localnet: 10 blocks an epoch (`agc_constants`), coinbase maturity 2 (`AGC_COINBASE_MATURITY`).
const EPOCH_LEN: u64 = 10;
const MATURITY: u64 = 2;
/// The city the payment's demurrage is routed to (any index on the 300-city roster).
const CITY: u32 = 7;

fn epoch_of(height: u64) -> u32 {
    u32::try_from(height / EPOCH_LEN).unwrap()
}

// ---- the wallet's view of the note tree, rebuilt with the wallet's own Poseidon2 -----------------------------------------------

struct Tree {
    zero: Vec<Field>,
    nodes: HashMap<(usize, u64), Field>,
}

fn node_hash(h: &mut Hasher, l: &Field, r: &Field) -> Field {
    h.sponge(&[tag("AGC/v1/node"), *l, *r]).unwrap()
}

impl Tree {
    fn new(h: &mut Hasher) -> Tree {
        let mut zero = vec![[0u8; 32]];
        for l in 0..TREE_DEPTH {
            let z = zero[l];
            zero.push(node_hash(h, &z, &z));
        }
        Tree { zero, nodes: HashMap::new() }
    }

    fn get(&self, level: usize, i: u64) -> Field {
        self.nodes.get(&(level, i)).copied().unwrap_or(self.zero[level])
    }

    fn insert(&mut self, h: &mut Hasher, index: u64, leaf: Field) {
        let (mut i, mut cur) = (index, leaf);
        self.nodes.insert((0, i), cur);
        for level in 0..TREE_DEPTH {
            let sib = self.get(level, i ^ 1);
            cur = if i & 1 == 1 { node_hash(h, &sib, &cur) } else { node_hash(h, &cur, &sib) };
            i >>= 1;
            self.nodes.insert((level + 1, i), cur);
        }
    }

    fn root(&self) -> Field {
        self.get(TREE_DEPTH, 0)
    }

    fn membership(&self, index: u64) -> Membership {
        let mut i = index;
        let path = (0..TREE_DEPTH)
            .map(|l| {
                let s = self.get(l, i ^ 1);
                i >>= 1;
                s
            })
            .collect();
        Membership { root: self.root(), index, path }
    }
}

/// One output of a block, as a wallet's chain source serves it.
#[derive(Clone)]
struct Out {
    commitment: Field,
    /// A leaf's 32 B tag field: a coinbase leaf's is the miner's choice, a payment output's is its 4 B view tag in bytes 0..4 and zeros after (D-904).
    tag_field: [u8; TAG_FIELD_LEN],
    ciphertext: [u8; CT_LEN],
    /// The handshake trailer a FIRST payment carries on its slot 0 output; `None` on every other output.
    trailer: Option<Box<[u8; TRAILER_LEN]>>,
    /// The output's slot in its payment (0 the first, 1 the second); a coinbase leaf has none and is `encrypted: false`.
    slot: u8,
    /// `false` for a public note's leaf (the matured coinbase): it has no view tag and no ciphertext.
    encrypted: bool,
}

const TAG_FIELD_LEN: usize = 32;

#[derive(Clone)]
struct BlockRec {
    hash: Field,
    prev: Field,
    epoch: u32,
    first_index: u64,
    outs: Vec<Out>,
}

/// What the test knows of each block's coinbase: the node derived the amount, the miner chose `(pk, tag_field)`.
#[derive(Clone, Copy)]
struct CoinbaseRec {
    pk: Field,
    tag_field: [u8; 32],
    amount: u64,
}

/// The wallet-side mirror of the node's chain: the tree, and every block as a source would serve it.
struct Chain {
    tree: Tree,
    next_leaf: u64,
    blocks: Vec<BlockRec>,
    coinbases: Vec<CoinbaseRec>,
    genesis_hash: Field,
}

impl Chain {
    /// **Story 16.38 (D-824 section 1): a chain whose tree already holds LocalNet's first leaf at index 0**, which belongs to the genesis and to no block, so
    /// block 1's first leaf is leaf 1. The leaf is the wallet's compiled-in constant (`agc_constants`), the very value the node's test pins to its own derivation.
    fn new(h: &mut Hasher, genesis_hash: Field) -> Chain {
        let mut tree = Tree::new(h);
        tree.insert(h, 0, agc_constants::agc_network_leaf(agc_constants::Network::LocalNet));
        Chain { tree, next_leaf: 1, blocks: Vec::new(), coinbases: Vec::new(), genesis_hash }
    }

    /// Takes one block the node kept, and rebuilds its leaves in consensus order: the matured coinbase of block `h - MATURITY`
    /// first, then each payment's recipient output and change output. ⛔ Checked against the NODE's `note_root` for the block.
    fn record(&mut self, h: &mut Hasher, block: &AgcBlock, hash: Field, amount: u64) {
        let height = block.header.height;
        assert_eq!(height as usize, self.blocks.len() + 1, "blocks are recorded in order");
        let first_index = self.next_leaf;
        let mut outs = Vec::new();
        if height > MATURITY {
            let m = self.coinbases[(height - MATURITY - 1) as usize];
            let born = height - MATURITY;
            let note = Note::new(h, m.pk, m.amount, from_u64(born), epoch_of(born)).unwrap();
            outs.push(Out { commitment: note.commitment, tag_field: m.tag_field, ciphertext: [0; CT_LEN], trailer: None, slot: 0, encrypted: false });
        }
        // Story 24.7a: a payment's two outputs carry a 4 B tag each, and a first payment's slot 0 output carries the 800 B handshake trailer.
        let mut push_pair = |outs: &mut Vec<Out>, carried: &tari_core::validation::payment::PairCarried, commitments: [Field; 2]| {
            for (index, (commitment, ct, tag)) in
                [(commitments[0], carried.ct0, carried.tag0), (commitments[1], carried.ct1, carried.tag1)].into_iter().enumerate()
            {
                let mut tag_field = [0u8; TAG_FIELD_LEN];
                tag_field[..tari_core::validation::payment::PAIR_TAG_LEN].copy_from_slice(&tag);
                let trailer = if index == 0 { carried.trailer.clone() } else { None };
                outs.push(Out { commitment, tag_field, ciphertext: ct, trailer, slot: index as u8, encrypted: true });
            }
        };
        for p in &block.body.payments {
            push_pair(&mut outs, &p.carried, [p.out0, p.out1]);
        }
        // Story 14.8a: then each two-input payment's recipient output and change output (the effect order, after the one-input payments').
        for p in &block.body.two_input_payments {
            push_pair(&mut outs, &p.carried, [p.out0, p.out1]);
        }
        for o in &outs {
            self.tree.insert(h, self.next_leaf, o.commitment);
            self.next_leaf += 1;
        }
        assert_eq!(self.tree.root(), block.header.note_root, "block {height}: the wallet's tree and the node's note_root must agree");
        let cb = block.body.coinbase.expect("a block above genesis has a coinbase");
        self.coinbases.push(CoinbaseRec { pk: cb.pk, tag_field: cb.tag_field, amount });
        let prev = self.blocks.last().map_or(self.genesis_hash, |b| b.hash);
        self.blocks.push(BlockRec { hash, prev, epoch: epoch_of(height), first_index, outs });
    }
}

/// `ChainSource` over the mirror (see the header: the node has no wallet-facing block reader yet).
struct MirrorSource<'a>(&'a Chain);

impl ChainSource for MirrorSource<'_> {
    fn genesis_leaf(&self) -> Option<Field> {
        Some(agc_constants::agc_network_leaf(agc_constants::Network::LocalNet))
    }

    fn tip(&mut self) -> Result<Tip, SourceError> {
        let b = self.0.blocks.last().ok_or(SourceError("no blocks".into()))?;
        Ok(Tip { height: self.0.blocks.len() as u64, hash: b.hash })
    }

    fn block_meta(&mut self, height: u64) -> Result<BlockMeta, SourceError> {
        let b = self.0.blocks.get((height - 1) as usize).ok_or(SourceError(format!("no block {height}")))?;
        Ok(BlockMeta { height, hash: b.hash, prev_hash: b.prev, epoch: b.epoch, first_index: b.first_index, output_count: b.outs.len() as u32 })
    }

    fn compact_outputs(&mut self, height: u64) -> Result<Vec<CompactOutput>, SourceError> {
        let b = &self.0.blocks[(height - 1) as usize];
        Ok(b.outs.iter().map(|o| CompactOutput { tag: o.tag_field[..4].try_into().unwrap(), trailer: o.trailer.clone(), encrypted: o.encrypted, slot: o.slot }).collect())
    }

    fn full_outputs(&mut self, height: u64, positions: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        let b = &self.0.blocks[(height - 1) as usize];
        Ok(positions.iter().map(|&p| FullOutput { commitment: b.outs[p as usize].commitment, ciphertext: b.outs[p as usize].ciphertext }).collect())
    }
}

/// A source that hides that it could serve encrypted outputs: what a wallet reading a node older than Story 9.5 would have.
struct PublicOnly<S>(S);

impl<S: ChainSource> ChainSource for PublicOnly<S> {
    fn genesis_leaf(&self) -> Option<Field> {
        self.0.genesis_leaf()
    }
    fn tip(&mut self) -> Result<Tip, SourceError> {
        self.0.tip()
    }
    fn block_meta(&mut self, height: u64) -> Result<BlockMeta, SourceError> {
        self.0.block_meta(height)
    }
    fn compact_outputs(&mut self, _: u64) -> Result<Vec<CompactOutput>, SourceError> {
        Err(SourceError("not served".into()))
    }
    fn full_outputs(&mut self, _: u64, _: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        Err(SourceError("not served".into()))
    }
    fn public_notes(&mut self, height: u64) -> Result<Vec<scan::PublicNote>, SourceError> {
        self.0.public_notes(height)
    }
    fn serves_encrypted_outputs(&self) -> bool {
        false
    }
}

/// ⭐ Story 9.5: what the node's routes serve is, block for block, what the test's mirror (built from the kept blocks with the wallet's own
/// Poseidon2) holds: pass 1's `epk` and tag for every encrypted leaf (and none for the matured coinbase's), pass 2's commitment and
/// ciphertext, and `GetViewTags` (answered from the live note tree) the first byte of every leaf's tag field, coinbase leaves included.
/// And the I-10 caps hold over the wire: the cap is served, the cap plus one is refused with the maximum in the message.
fn assert_routes_match_the_mirror(rig: &Rig, chain: &Chain, node: &str) {
    let t = GrpcTransport::new(node).unwrap();
    let tip = chain.blocks.len() as u64;
    let page = t.encrypted_outputs(0, 32, None).expect("exactly the cap is served");
    assert_eq!(page.tip.height, tip);
    assert_eq!((page.max_range, page.blocks.len() as u64), (32, tip.min(31) + 1), "heights 0..32, clamped to the tip");
    for eb in &page.blocks {
        if eb.height == 0 {
            assert!(eb.outputs.is_empty() && eb.output_count == 0, "genesis has no leaves");
            continue;
        }
        let mine = &chain.blocks[(eb.height - 1) as usize];
        assert_eq!((eb.hash, eb.first_index, eb.output_count as usize), (mine.hash, mine.first_index, mine.outs.len()), "block {}", eb.height);
        let lead = usize::from(eb.height > MATURITY);
        assert_eq!(eb.outputs.len(), mine.outs.len() - lead, "block {}: every leaf but the coinbase is encrypted", eb.height);
        for o in &eb.outputs {
            let m = &mine.outs[o.offset as usize];
            assert!(o.offset as usize >= lead);
            assert_eq!((o.tag, o.trailer.as_deref()), (<[u8; 4]>::try_from(&m.tag_field[..4]).unwrap(), m.trailer.as_deref()), "block {} offset {}", eb.height, o.offset);
        }
        if !eb.outputs.is_empty() {
            let positions: Vec<u32> = eb.outputs.iter().rev().map(|o| o.offset).collect();
            let cts = t.ciphertexts(eb.height, &positions).expect("pass 2");
            assert_eq!(cts.hash, mine.hash);
            for (p, c) in positions.iter().zip(&cts.outputs) {
                let m = &mine.outs[*p as usize];
                assert_eq!((c.commitment, c.ciphertext), (m.commitment, m.ciphertext), "block {} position {p}", eb.height);
            }
            // A public leaf has no ciphertext: asking for one is refused, not answered with zeros.
            if lead == 1 {
                assert!(t.ciphertexts(eb.height, &[0]).is_err(), "the matured coinbase leaf is not an encrypted output");
            }
        }
    }
    // The caps, over the wire.
    match t.encrypted_outputs(0, 33, None) {
        Err(wallet::submit::TransportError::Unreachable(m)) => assert!(m.contains("32") && m.contains("ask again in pieces"), "{m}"),
        other => panic!("expected the range refusal, got {other:?}"),
    }
    assert!(t.encrypted_outputs(0, u64::MAX, None).is_err());
    let at_cap: Vec<u32> = vec![0; 4_096];
    // Exactly the cap passes the position check and reaches the block: the refusal is genesis' (no encrypted output), never the cap's.
    match t.ciphertexts(0, &at_cap) {
        Err(e) => {
            let m = format!("{e:?}");
            assert!(m.contains("has no encrypted output at position 0") && !m.contains("ask again in pieces"), "{m}");
        },
        Ok(page) => panic!("genesis holds no output at position 0: {page:?}"),
    }
    match t.ciphertexts(0, &vec![0; 4_097]) {
        Err(wallet::submit::TransportError::Unreachable(m)) => assert!(m.contains("4096") && m.contains("ask again in pieces"), "{m}"),
        other => panic!("expected the position refusal, got {other:?}"),
    }
    // The live view-tag read: one byte per leaf, equal to the first byte of the mirror's tag field.
    let total: u64 = chain.next_leaf;
    let tags = rig.rt.block_on(rig.client.clone().get_view_tags(tari_rpc::GetViewTagsRequest { start: 0, end: total + 5 })).expect("live view tags").into_inner();
    assert_eq!(tags.next_index, total);
    // Story 16.38: leaf 0 is the network's first leaf (a zero tag field), which belongs to no block; every other leaf is a block's.
    let want: Vec<u8> = std::iter::once(0u8).chain(chain.blocks.iter().flat_map(|b| b.outs.iter().map(|o| o.tag_field[0]))).collect();
    assert_eq!(tags.tags, want, "the live note tree's tags are the network's first leaf's, then the blocks' tags");
    let wide = rig.rt.block_on(rig.client.clone().get_view_tags(tari_rpc::GetViewTagsRequest { start: 0, end: tags.max_range + 1 }));
    assert_eq!(wide.unwrap_err().code(), tonic::Code::OutOfRange);
}

// ---- the node, served over a socket ---------------------------------------------------------------------------------------------

struct Rig {
    rt: tokio::runtime::Runtime,
    driver: Arc<dyn ChainModelDriver>,
    client: BaseNodeClient<tonic::transport::Channel>,
    addr: SocketAddr,
    rules: BaseNodeConsensusManager,
    /// Story 21.20: the state machine's status the server reads its `synced` from (default: not synced).
    status_tx: tokio::sync::watch::Sender<tari_core::base_node::state_machine_service::states::StatusInfo>,
    // Held so the node's data directory and its shutdown signal outlive the test body.
    _dir: tempfile::TempDir,
    _shutdown: tari_shutdown::Shutdown,
}

fn start_node(allow: Vec<GrpcMethod>) -> Rig {
    start_node_with(allow, false)
}

/// Story 21.8: [`start_node`], pruning or not.
fn start_node_with(allow: Vec<GrpcMethod>, prune_proofs: bool) -> Rig {
    let options = tari_core::chain_storage::agc_selector::HostOptions { prune_proofs, ..Default::default() };
    start_node_in(tempfile::tempdir().unwrap(), allow, options)
}

/// Story 21.15: a node over a given data directory and the host's own options (a restart, a pool of a chosen size).
fn start_node_in(dir: tempfile::TempDir, allow: Vec<GrpcMethod>, options: tari_core::chain_storage::agc_selector::HostOptions) -> Rig {
    start_node_stamping(dir, allow, options, false)
}

/// Story 21.20: [`start_node_in`] with the server stamping `synced` and `tip_age_secs` on the replies of the wallet routes (`stamps`), or not (every
/// older test, whose replies are compared whole).
fn start_node_stamping(dir: tempfile::TempDir, allow: Vec<GrpcMethod>, options: tari_core::chain_storage::agc_selector::HostOptions, stamps: bool) -> Rig {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let guard = rt.enter();
    let mut f = fixture_in(dir, true, true, allow, rules(), options);
    f.server.stamps_sync = stamps;
    drop(guard);
    let driver = f.driver().expect("the AGC engine is in the slot");
    let Fixture { server, _dir, _shutdown, status_tx } = f;
    // Reserve a free loopback port, then let tonic have it.
    let addr = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap()
    };
    rt.spawn(async move {
        tonic::transport::Server::builder().add_service(BaseNodeServer::new(server)).serve(addr).await.expect("the gRPC server");
    });
    let url = format!("http://{addr}");
    let started = Instant::now();
    let client = loop {
        match rt.block_on(BaseNodeClient::connect(url.clone())) {
            Ok(c) => break c,
            Err(e) if started.elapsed() < Duration::from_secs(10) => {
                let _ = e;
                std::thread::sleep(Duration::from_millis(50));
            },
            Err(e) => panic!("the node's gRPC server did not come up: {e}"),
        }
    };
    Rig { rt, driver, client, addr, rules: rules(), status_tx, _dir, _shutdown }
}

/// Mines one block the way `agc_miner` does (template, merge-mining proof of work, `SubmitAgcBlock`) paying `(pk, tag_field)`, and
/// records it in the mirror. The template is asked of the driver directly only because the RPC does not carry the amount the node
/// derived for the coinbase, which the test needs to know the note.
fn mine(rig: &mut Rig, h: &mut Hasher, chain: &mut Chain, pk: Field, tag_field: [u8; 32]) -> (AgcBlock, tari_rpc::AgcSubmitResponse) {
    let mut cb = pk.to_vec();
    cb.extend_from_slice(&tag_field);
    let template = rig.driver.build_template(cb, TEMPLATE_HEADER_BYTES).expect("a template");
    assert_eq!(template.degraded_after, None);
    let native = AgcBlock::from_bytes(&template.block_bytes).unwrap();
    let proto = tari_rpc::AgcBlock::try_from(&native).unwrap();
    let height = proto.header.as_ref().unwrap().height;
    let mm_hash = merge_mining_hash_of(&proto, NET).unwrap();
    let (pow_data, _) = build_pow(&rig.rules, height, mm_hash, MoneroTemplate::canned().unwrap()).unwrap();
    let mined = with_pow_data(proto, pow_data).unwrap();
    let accepted = rig.rt.block_on(rig.client.submit_agc_block(mined)).expect("the node accepts the mined block").into_inner();
    assert_eq!(accepted.height, height);
    // Read the block back from the node's own kept copy, not from what was sent.
    let kept = rig.driver.block_bytes_at(height).unwrap().expect("the node kept the block");
    let block = AgcBlock::from_bytes(&kept).unwrap();
    let hash: Field = accepted.block_hash.as_slice().try_into().unwrap();
    chain.record(h, &block, hash, u64::try_from(template.coinbase_amount).unwrap());
    (block, accepted)
}

/// ⭐ **Story 18.19 (K3, K11): the two halves combine, and the node accepts the batch.** The tool's own functions (`agc_node::authority_sign`): one
/// unsigned batch, each half signed on its own copy with its own key, combined, and judged by the node's own offline check.
///
/// ⚠️ The LIVE part (an in-process node over gRPC: the tool's `submit`, a mined block, `GetAgcCityKey` pending, the switch, an award under the new
/// key) needs a node that HAS a founder key, so it runs only in a build with the two LocalNet signer features (published, worthless keys):
///   cargo test --release -p agc_node --features localnet-foundation-signer,localnet-checkpoint-signer --lib -- --test-threads=1 story_18_19
#[test]
fn story_18_19_the_halves_combine_and_the_node_accepts_the_batch() {
    use crate::authority_sign::{self as sign, CityKeyMaterial, FounderKeyMaterial, FoundationKeyMaterial, Item, Kind, RekeyKey, RekeySpec, SignContext, Trust};
    use zeroize::Zeroizing;
    // Stories 23.4 and 23.5: a throwaway Foundation or founder key is hybrid: this Ed25519 seed and SLH-DSA material made from its first byte.
    let hybrid = |seed: [u8; 32]| FoundationKeyMaterial { ed_seed: Zeroizing::new(seed), slh_material: Zeroizing::new([seed[0] ^ 0x40; 48]) };
    // Story 23.3 (D-844): the city's NEW key is a hybrid key (both halves' secrets); since Story 23.4 so is the Foundation's, and since Story 23.5 the founder's.
    let new_city_key = CityKeyMaterial { ed_seed: Zeroizing::new([0x33u8; 32]), slh_material: Zeroizing::new([0x44u8; 48]) };
    let new_public = new_city_key.public();
    let spec = |not_after_epoch| RekeySpec {
        city: CITY,
        new_key: new_public,
        revision: 1,
        not_after_epoch,
        reason_code: 1,
        reason: b"the city key was stolen".to_vec(),
    };
    // The two halves of one batch, each on its own copy, then combined and read back from the item's wire bytes.
    let two_halves = |not_after, foundation: &FoundationKeyMaterial, founder: &FounderKeyMaterial, policy_check: bool| -> Item {
        let body = sign::make_rekey(NET, &spec(not_after)).expect("an unsigned batch");
        let cx = SignContext { network: NET, signer_index: 0, partial: false, policy_check };
        let (mut a, mut b) = (body.clone(), body);
        sign::sign_rekey_half(&cx, RekeyKey::Foundation(foundation), &mut a).expect("the Foundation half");
        sign::sign_rekey_half(&cx, RekeyKey::Founder(founder), &mut b).expect("the founder half");
        assert!(a.founder_signatures.is_empty() && b.foundation_signatures.is_empty(), "each copy holds its own half only");
        let item = sign::combine(vec![Item::Rekey(a), Item::Rekey(b)]).expect("combines");
        assert_eq!(Item::from_wire(&item.to_wire().unwrap(), None).expect("the tool reads its own item"), item);
        assert_eq!(item.kind(), Kind::Rekey);
        item
    };
    let (f, c) = ([0x11u8; 32], [0x22u8; 32]);
    let Item::Rekey(batch) = two_halves(2, &hybrid(f), &hybrid(c), false) else { panic!("a rekey") };
    let signers = |seed| Trust::SignerKeys { keys: vec![hybrid(seed).public()], threshold: 1 };
    let keys = |seed| Trust::FounderKeys { keys: vec![hybrid(seed).public()], threshold: 1 };
    let verdict = sign::verify_rekey(&batch, NET, &signers(f), &keys(c)).unwrap();
    assert!(verdict.accepted, "{}", verdict.says);
    assert!(!sign::verify_rekey(&batch, NET, &signers(c), &keys(f)).unwrap().accepted);
    // One key can never make both halves, with the policy check off.
    let cx = SignContext { network: NET, signer_index: 0, partial: false, policy_check: false };
    let mut half = sign::make_rekey(NET, &spec(2)).unwrap();
    sign::sign_rekey_half(&cx, RekeyKey::Foundation(&hybrid(f)), &mut half).unwrap();
    let before = half.clone();
    let e = sign::sign_rekey_half(&cx, RekeyKey::Founder(&hybrid(f)), &mut half).unwrap_err();
    assert!(e.contains("one key may not sign both halves") && half == before, "{e}");
    // ... and the other way round: the founder half first, then a Foundation key whose Ed25519 half is that same key.
    let mut half = sign::make_rekey(NET, &spec(2)).unwrap();
    sign::sign_rekey_half(&cx, RekeyKey::Founder(&hybrid(c)), &mut half).unwrap();
    let before = half.clone();
    let e = sign::sign_rekey_half(&cx, RekeyKey::Foundation(&hybrid(c)), &mut half).unwrap_err();
    assert!(e.contains("one key may not sign both halves") && half == before, "{e}");
    // A new key the network already knows is refused before anyone signs; so is revision 0.
    let genesis_city_key = sign::genesis_city_key_for_test(NET, CITY);
    assert!(sign::make_rekey(NET, &RekeySpec { new_key: genesis_city_key, ..spec(2) }).unwrap_err().contains("genesis table"));
    assert!(sign::make_rekey(NET, &RekeySpec { revision: 0, ..spec(2) }).unwrap_err().contains("revision"));
    // A Foundation or founder public key of the network is never a city's new key. (LocalNet's own alone: the Foundation's here in every build; the
    // founder's exists only in the signer-feature build, below.)
    let (foundation_set, founder_set) = sign::role_keys_for_test(NET);
    assert!(!foundation_set.is_empty());
    // Both sets give both halves of every key, Ed25519 first.
    let halves = |set: &Vec<[u8; 32]>| set.iter().enumerate().map(|(n, k)| (*k, n % 2 == 0)).collect::<Vec<_>>();
    for (role_key, is_ed25519) in halves(&foundation_set).into_iter().chain(halves(&founder_set)) {
        // A role key's 32 bytes as a HALF of a city's new key (the other half fresh) are refused all the same: in the SLH-DSA place, and an Ed25519 key in
        // the Ed25519 place too (an SLH-DSA half is not a curve point, so that place refuses it for its form first).
        let mut places = vec![[&new_public[..32], role_key.as_slice()].concat()];
        if is_ed25519 {
            places.push([role_key.as_slice(), &new_public[32..]].concat());
        }
        for place in places {
            let as_half: phase1_math::CityPublicKey = place.try_into().unwrap();
            let e = sign::make_rekey(NET, &RekeySpec { new_key: as_half, ..spec(2) }).unwrap_err();
            assert!(e.contains("Foundation or founder key"), "{e}");
        }
    }
    assert!(sign::make_rekey(NET, &RekeySpec { new_key: [0; 64], ..spec(2) }).unwrap_err().contains("not a usable"));

    #[cfg(not(all(feature = "localnet-foundation-signer", feature = "localnet-checkpoint-signer")))]
    eprintln!("story_18_19: the LIVE-NODE part is not in this build (it needs --features localnet-foundation-signer,localnet-checkpoint-signer)");
    #[cfg(all(feature = "localnet-foundation-signer", feature = "localnet-checkpoint-signer"))]
    {
        let published = tari_core::consensus::localnet_checkpoint_signer::secret();
        let ckp = FounderKeyMaterial { ed_seed: published.ed_seed.into(), slh_material: published.slh_seed_material.into() };
        let fdn = sign::localnet_foundation_key_for_test();
        assert_eq!((foundation_set.len(), founder_set.len()), (2, 2), "both published LocalNet keys are in this build (two halves each), and each was refused above");
        // A build that has NO Foundation set for a network (this one, off LocalNet) FAILS there: it never reads that as "no keys" and passes a check in silence.
        let off = tari_common::configuration::Network::MainNet;
        let e = sign::make_rekey(off, &spec(2)).unwrap_err();
        assert!(e.contains("no Foundation signer set"), "{e}");
        let mut unsigned = sign::make_rekey(NET, &spec(2)).unwrap();
        let e = sign::sign_rekey_half(&SignContext { network: off, ..cx }, RekeyKey::Founder(&hybrid(f)), &mut unsigned).unwrap_err();
        assert!(e.contains("no Foundation signer set") && unsigned.founder_signatures.is_empty(), "{e}");
        // With the policy ON, the published Foundation key cannot make the founder half, nor the founder key the Foundation half.
        let on = SignContext { policy_check: true, ..cx };
        for wrong in [RekeyKey::Founder(&fdn), RekeyKey::Foundation(&ckp)] {
            let mut b = sign::make_rekey(NET, &spec(2)).unwrap();
            let role = wrong.role();
            let e = sign::sign_rekey_half(&on, wrong, &mut b).unwrap_err();
            assert!(e.contains("belongs to the other role"), "{role:?}: {e}");
        }
        let rig = start_node(vec![GrpcMethod::SubmitAgcItem, GrpcMethod::GetAgcCityKey, GrpcMethod::GetAgcCityCounter]);
        let mine_one = |rig: &Rig| {
            let tip = rig.driver.tip().unwrap().expect("a tip").height;
            let mut cb = vec![0u8; 64];
            cb[31] = 1;
            cb[24] = u8::try_from(tip % 200).unwrap() + 1;
            let template = rig.driver.build_template(cb, TEMPLATE_HEADER_BYTES).expect("a template");
            let proto = tari_rpc::AgcBlock::try_from(&AgcBlock::from_bytes(&template.block_bytes).unwrap()).unwrap();
            let height = proto.header.as_ref().unwrap().height;
            let mm_hash = merge_mining_hash_of(&proto, NET).unwrap();
            let (pow_data, _) = build_pow(&rig.rules, height, mm_hash, MoneroTemplate::canned().unwrap()).unwrap();
            rig.rt.block_on(rig.client.clone().submit_agc_block(with_pow_data(proto, pow_data).unwrap())).expect("the mined block");
            height
        };
        let state = |rig: &Rig| rig.rt.block_on(rig.client.clone().get_agc_city_key(tari_rpc::AgcCityKeyRequest { city: CITY })).expect("the city key").into_inner();
        for _ in 0..EPOCH_LEN {
            mine_one(&rig);
        }
        let off_roster = rig.rt.block_on(rig.client.clone().get_agc_city_key(tari_rpc::AgcCityKeyRequest { city: 4_000_000 }));
        assert_eq!(off_roster.expect_err("a city on no roster").code(), tonic::Code::InvalidArgument);
        let before = state(&rig);
        assert_eq!((before.tip_epoch, before.revision_in_force, before.has_rekey), (1, 0, false));
        let item = two_halves(2, &fdn, &ckp, true);
        let verdict = sign::verify(&item, NET, &Trust::Network).unwrap();
        assert!(verdict.accepted, "{}", verdict.says);
        let reply = sign::submit(&rig.addr.to_string(), &item).expect("the node accepts the combined batch");
        assert!(reply.contains("accepted by the node: rekey"), "{reply}");
        let seal_height = mine_one(&rig);
        // An award signed with the city's OLD (published LocalNet) key, offered to the node: the refusal whole, as the drill matches it.
        let old_city_key = {
            let secret = tari_core::chain_storage::authority_sig::localnet_city_secret(CITY);
            CityKeyMaterial { ed_seed: secret.ed_seed.into(), slh_material: secret.slh_seed_material.into() }
        };
        let award_by = |city_key: &CityKeyMaterial, n: u8| {
            let mut commitment = [0u8; 32];
            commitment[31] = n;
            // Within MAX_AWARD_EXPIRY_EPOCHS of the epoch it registers in (the node judges that before the key).
            let expiry_epoch = state(&rig).tip_epoch + 5;
            let terms = phase1_math::AwardTerms { code: [n; 32], city: CITY, total: phase1_math::COIN, schedule: vec![10_000], commitment, expiry_epoch };
            Item::Award(sign::sign_award(NET, false, city_key, terms).unwrap())
        };
        let refusal = |item: &Item| sign::submit(&rig.addr.to_string(), item).expect_err("refused");
        let e = refusal(&award_by(&old_city_key, 7));
        assert!(e.contains("(InvalidArgument)") && e.contains("award 0 was refused: CityKeyBeingReplaced"), "{e}");
        let pending = state(&rig);
        assert_eq!(
            (pending.has_rekey, pending.rekey_pending, pending.rekey_revision, pending.rekey_seal_height, pending.rekey_switch_epoch, pending.revision_in_force),
            (true, true, 1, seal_height, 4, 0),
            "the pending re-key and its switch epoch"
        );
        assert_eq!((pending.rekey_new_key, pending.key_in_force), (new_public.to_vec(), before.key_in_force));
        while state(&rig).tip_epoch < 4 {
            mine_one(&rig);
        }
        let switched = state(&rig);
        assert_eq!((switched.revision_in_force, switched.key_in_force, switched.rekey_pending), (1, new_public.to_vec(), false));
        // After the switch the old key is refused for its SIGNATURE.
        let e = refusal(&award_by(&old_city_key, 8));
        assert!(e.contains("(InvalidArgument)") && e.contains("the signature does not verify under the city's own key"), "{e}");
        // The first item under the new key: accepted, mined (the city's outflow rises), and offered again it is refused as an award the chain holds.
        let first = award_by(&new_city_key, 9);
        let outflow = |rig: &Rig| rig.rt.block_on(rig.client.clone().get_agc_city_counter(tari_rpc::AgcCityCounterRequest { city: CITY })).unwrap().into_inner().outflow.parse::<u128>().unwrap();
        let before = outflow(&rig);
        sign::submit(&rig.addr.to_string(), &first).expect("an award under the new key is accepted");
        mine_one(&rig);
        assert!(outflow(&rig) > before, "the award's fee is the city's outflow");
        let e = refusal(&first);
        assert!(e.contains("(InvalidArgument)") && e.contains("duplicate C"), "{e}");
    }
}

/// A wallet file as `create` and `restore` make one: `entropy` is the seed `keys` come from. DW-1426: the scan derives each held note's spend key from
/// the file's OWN seed (Story 21.19), so a file sealed under another seed sees none of its spends.
fn new_store(dir: &Path, name: &str, entropy: &[u8], keys: &Keys) -> Store {
    let of_seed = Keys::from_entropy(entropy, agc_constants::Network::LocalNet, &mut Hasher::new().unwrap()).unwrap();
    assert_eq!(of_seed.address(), keys.address(), "the wallet file's seed gives its address");
    Store::create(&dir.join(name), "pw", Kdf::TESTING, entropy, agc_constants::Network::LocalNet, keys.address(), true).unwrap()
}

fn payment_status(rig: &Rig, wire: &[u8]) -> tari_rpc::AgcPaymentStatusResponse {
    let nullifier = wallet::send::wire_nullifier(wire).unwrap().to_vec();
    rig.rt.block_on(rig.client.clone().get_agc_payment_status(tari_rpc::AgcPaymentStatusRequest { nullifier, payment: wire.to_vec(), ..Default::default() })).unwrap().into_inner()
}

fn payment_status_with_evidence(rig: &Rig, wire: &[u8]) -> tari_rpc::AgcPaymentStatusResponse {
    let nullifier = wallet::send::wire_nullifier(wire).unwrap().to_vec();
    rig.rt.block_on(rig.client.clone().get_agc_payment_status(tari_rpc::AgcPaymentStatusRequest { nullifier, payment: wire.to_vec(), with_evidence: true })).unwrap().into_inner()
}

fn accepted_hash(rig: &Rig, height: u64) -> Vec<u8> {
    let kept = rig.driver.block_bytes_at(height).unwrap().expect("the node kept the block");
    AgcBlock::from_bytes(&kept).unwrap().hash_for_network(NET).as_slice().to_vec()
}

fn city_counter(rig: &Rig, city: u32) -> u128 {
    let r = rig.rt.block_on(rig.client.clone().get_agc_city_counter(tari_rpc::AgcCityCounterRequest { city })).unwrap().into_inner();
    r.demurrage_in.parse().unwrap()
}

/// ⭐ Story 3.7: a one-input payment built from `notes` with the WALLET'S OWN membership paths (`Store::membership`, the tree its scan kept and the node's
/// root confirmed), never from the test's mirror.
fn build_from(
    h: &mut Hasher,
    keys: &Keys,
    store: &Store,
    notes: &[Note],
    prover: &PinnedProver,
    recipient: wallet::pair::PairAddress,
    amount: u64,
    epoch: u32,
) -> BuiltPayment {
    let look = |n: &Note| n.leaf_index.and_then(|i| store.membership(&mut Hasher::new().unwrap(), i).ok());
    let plan = submit::plan_spend(Some(CITY), None, recipient, amount, epoch).expect("a city is chosen");
    let exclude = store.award_pks().unwrap();
    // A fresh `Payer` per payment: the recipient is a stranger every time, so each payment is a FIRST payment and carries its handshake (1,551 B).
    build_payment(h, keys, &mut Payer::new(), notes, &exclude, &look, &plan.request, prover).expect("a payment is built")
}

/// A transport call made from the test thread (which is not inside any runtime).
fn offer(path: &Path, t: &GrpcTransport) -> Result<(), SubmitError> {
    submit::submit(path, t, None)
}

/// The wallet cannot import the node, so its finality floor and this test's localnet constants are copies: pinned here, where both
/// sides are in scope, so a change on either side fails a test instead of drifting. (No toolchain needed: this runs everywhere.)
#[tokio::test]
async fn the_wallets_copies_of_the_nodes_constants_agree_with_the_node() {
    use tari_transaction_components::consensus::ConsensusConstants;
    // The node's own answer: the safe depth its status RPC reports is its rewind depth.
    let node = fixture(true, true, vec![GrpcMethod::GetAgcPaymentStatus]);
    let safe_depth = node.driver().expect("an AGC node").payment_status([0u8; 32]).unwrap().safe_depth;
    assert_eq!(wallet::grpc::SAFE_DEPTH_FLOOR, safe_depth);
    // Story 21.19: the largest answer the wallet reads is within what this server may encode. Story 24.7a (D-910): a pass-1 answer is bounded by the node in ENCODED bytes (4 MiB),
    // the wallet holds the same figure as its per-page bound, and both are inside the wallet's decode limit and this server's encoding limit.
    assert!(wallet::grpc::MAX_ANSWER_BYTES <= tari_common::MAX_GRPC_MESSAGE_SIZE);
    assert_eq!(wallet::grpc::MAX_PASS_ONE_PAGE_BYTES as u64, tari_core::chain_storage::chain_model_driver::MAX_PASS_ONE_ANSWER_BYTES);
    assert!(wallet::grpc::MAX_PASS_ONE_PAGE_BYTES < wallet::grpc::MAX_ANSWER_BYTES);
    assert_eq!(EPOCH_LEN, ConsensusConstants::agc_blocks_per_epoch(NET));
    assert_eq!(MATURITY, ConsensusConstants::agc_coinbase_maturity(NET));
}

/// ⭐ JR-9 through the handler: the junk-proof budget is the CALLER's ADDRESS. Payments that pass the cheap checks with a proof
/// that does not verify, all from one address, stop being verified (`ResourceExhausted` or `PermissionDenied`) within that
/// sender's burst plus a ban's worth of failed proofs; a caller at another address is still judged on its payment
/// (`InvalidArgument`). Fails if the handler drops `remote_addr`, keys every caller alike, or submits as `Local`.
#[tokio::test]
async fn a_payment_submit_is_charged_to_the_callers_address() {
    use tari_core::{
        agc_service::junk_defence::{DROP_SCORE, FAILED_PROOF_PENALTY, NEW_PEER_BURST},
        validation::payment::{PairCarried, PaymentTransaction, CT_LEN, PAIR_TAG_LEN},
    };
    use minotari_app_grpc::tari_rpc::base_node_server::BaseNode;
    use tonic::{transport::server::TcpConnectInfo, Request};
    let agc = fixture(true, true, vec![GrpcMethod::SubmitAgcPayment]);
    let root = tari_core::blocks::genesis_block::get_agc_genesis_block(NET).header.note_root;
    let field = |n: u64| {
        let mut f = [0u8; 32];
        f[24..].copy_from_slice(&n.to_be_bytes());
        f
    };
    // Shaped to pass every cheap check (the genesis root, a fee above any floor), with a zeroed proof that does not verify.
    let wire = |n: u64| {
        PaymentTransaction {
            root,
            nullifier: field(1_000_000 + n),
            out0: field(2_000_000 + 2 * n),
            out1: field(2_000_001 + 2 * n),
            epoch: 0,
            city: 0,
            fee: 800_000,
            owed: 0,
            carried: PairCarried {
                ct0: [n as u8; CT_LEN],
                tag0: field(n)[..PAIR_TAG_LEN].try_into().unwrap(),
                ct1: [(n >> 8) as u8; CT_LEN],
                tag1: field(n + 7)[..PAIR_TAG_LEN].try_into().unwrap(),
                trailer: None,
            },
            // A canonical proof that verifies nothing (G1's generator in each of the nine point slots, every scalar zero), so it gets past the strict codec and the
            // VERIFIER is what fails it (Story 14.8; an all-zero proof would be refused by the codec first, which costs nothing).
            proof: {
                let mut p = vec![0u8; 512];
                for o in [0usize, 32, 64, 96, 128, 160, 192, 224, 448] {
                    p[o] = 0x80;
                    p[o + 31] = 1;
                }
                p
            },
        }
        .to_wire_bytes()
        .expect("wire")
    };
    let from = |n: u64, ip: [u8; 4]| {
        let mut r = Request::new(tari_rpc::SubmitAgcPaymentRequest { payment: wire(n) });
        r.extensions_mut().insert(TcpConnectInfo { local_addr: None, remote_addr: Some(std::net::SocketAddr::from((ip, 40_000))) });
        r
    };
    let attempts = NEW_PEER_BURST + u64::from(DROP_SCORE / FAILED_PROOF_PENALTY) + 1;
    let mut refused = Vec::new();
    let mut stopped = None;
    for n in 0..attempts {
        let e = agc.server.submit_agc_payment(from(n, [10, 0, 0, 1])).await.expect_err("a zeroed proof is never accepted");
        match e.code() {
            tonic::Code::InvalidArgument => refused.push(e.message().to_string()),
            code @ (tonic::Code::ResourceExhausted | tonic::Code::PermissionDenied) => {
                stopped = Some(code);
                break;
            },
            other => panic!("attempt {n}: {other:?} {e:?}"),
        }
    }
    assert!(stopped.is_some(), "one address's failed proofs were never charged to it: {refused:?}");
    let e = agc.server.submit_agc_payment(from(attempts + 1, [10, 0, 1, 1])).await.unwrap_err();
    assert_eq!(e.code(), tonic::Code::InvalidArgument, "another address is judged on its payment: {e:?}");
}


#[test]
#[ignore = "builds a REAL PLONK payment: needs the pinned prover assets (AGC_PLONK_DIR); run with --include-ignored where Go and the Ignition files exist (DW-834)"]
fn two_wallets_one_live_node_a_pays_b_and_the_city_counter_moves_by_exactly_owed() {
    let allow = vec![
        GrpcMethod::GetVersion,
        GrpcMethod::SubmitAgcPayment,
        GrpcMethod::GetAgcPaymentStatus,
        GrpcMethod::GetAgcCityCounter,
        // Story 16.9: the wallet's own counter read is the paged one; the named route above is the test's own oracle for it.
        GrpcMethod::GetAgcCityCounters,
        GrpcMethod::GetAgcTerm,
        GrpcMethod::GetAgcPublicNotes,
        GrpcMethod::GetAgcEncryptedOutputs,
        GrpcMethod::GetAgcCiphertexts,
        GrpcMethod::GetViewTags,
    ];
    let mut rig = start_node(allow);
    let dir = tempfile::tempdir().unwrap();
    let mut h = Hasher::new().unwrap();
    let prover = PinnedProver::pinned().expect("the pinned PLONK prover assets (AGC_PLONK_DIR, DW-834)");
    let (seed_a, a) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let (seed_b, b) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let mut store_a = new_store(dir.path(), "a.agcw", &seed_a, &a);
    let mut store_b = new_store(dir.path(), "b.agcw", &seed_b, &b);

    let genesis_hash: Field = rig.driver.hash_at(0).unwrap().expect("genesis").as_slice().try_into().unwrap();
    let mut chain = Chain::new(&mut h, genesis_hash);

    // ---- A mines the first ten blocks (the 10th opens epoch 1), so A's coins are real coinbase notes the node derived.
    for height in 1..=10u64 {
        mine(&mut rig, &mut h, &mut chain, a.address().pk, [height as u8; 32]);
    }
    // Blocks 1..=8 have matured into the tree (block k's coinbase is leaf k-1, appended by block k+2).
    // ⭐ Story 3.7: A FINDS them through the routes of the live node, and keeps its own note tree, confirmed against the node's root. Nothing is added by hand.
    let node = rig.addr.to_string();
    let key_a = ScanKey::from_keys(&a).unwrap();
    let scan_a = scan::sync(&mut store_a, &key_a, &mut local_source(&node), &mut h).expect("A scans through the routes");
    assert_eq!(scan_a.found.len(), 8, "{:?}", scan_a.messages());
    assert_eq!(store_a.tree_verified_height(), Some(10), "the wallet's tree was compared with the node's root at the tip");
    assert_eq!(store_a.tree_root(&mut h).unwrap(), Some(chain.tree.root()), "and it is the root the test's independent mirror holds");
    let a_notes = store_a.notes().unwrap();
    for k in 1..=8u64 {
        // The mirror's independent account of each coinbase note: the same commitment, at the same leaf.
        let rec = chain.coinbases[(k - 1) as usize];
        let want = Note::new(&mut h, rec.pk, rec.amount, from_u64(k), epoch_of(k)).unwrap();
        assert_eq!((a_notes[(k - 1) as usize].commitment, a_notes[(k - 1) as usize].leaf_index), (want.commitment, Some(k)), "coinbase {k}");
        // and the wallet's own path for it folds to the mirror's root
        let m = store_a.membership(&mut h, k).expect("a path for every held note");
        assert_eq!((m.root, wallet::send::root_through(&mut h, &want.commitment, &m).unwrap()), (chain.tree.root(), chain.tree.root()));
    }
    assert!(a_notes.iter().all(|n| n.amount > 100 * COIN), "a coinbase is thousands of coins");

    // ---- A pays B 100 coins to CITY. The next block is 11, in epoch 1; A's notes are stamped epoch 0, so age 1 and owed > 0.
    let epoch = epoch_of(11);
    let p1 = build_from(&mut h, &a, &store_a, &a_notes, &prover, b.pair_address().clone(), 100 * COIN, epoch);
    assert!(p1.statement.owed > 0 && p1.selection.age == 1 && u32::from(p1.statement.city) == CITY);
    // Story 21.9: in the wallet's own outbox (the store is `a.agcw` in this directory), where its scan looks for the payments to match each block against.
    std::fs::create_dir_all(dir.path().join("outbox")).unwrap();
    let outbox = dir.path().join("outbox").join("p1.agcpay");
    p1.write_to(&outbox).unwrap();
    let before = city_counter(&rig, CITY);
    assert_eq!(before, 0, "nothing has been credited to the city yet");

    // The transport the wallet ships with: the node's own safe depth (1,440 since Story 1.25) governs when a payment is forgotten.
    let strict = GrpcTransport::new(&node).unwrap().with_network(agc_constants::Network::LocalNet);
    let relaxed = GrpcTransport::new(&node).unwrap().with_final_depth(2).with_network(agc_constants::Network::LocalNet);

    // Submit: accepted, and the node holds it pending.
    offer(&outbox, &strict).expect("the node accepts a real payment");
    let st = payment_status(&rig, &p1.wire);
    assert_eq!(st.state, tari_rpc::AgcPaymentState::AgcPaymentPending as i32);
    assert_eq!((st.tip_height, st.safe_depth), (10, 1_440));
    // ⭐ Story 3.7 (DW-268): a RETRY (as after a submit that timed out with the payment already in the node's pool) asks the node where the payment is
    // FIRST and does not offer it again: the node already holds it, so the answer is "pending", never `NullifierConflict`.
    assert_eq!(route::offer_file(&outbox, &strict, None).expect("the retry"), route::Offered::AlreadyPending);
    assert_eq!(payment_status(&rig, &p1.wire).state, tari_rpc::AgcPaymentState::AgcPaymentPending as i32, "and the pool still holds exactly the one payment");

    // ---- DOUBLE SPEND, in the pool: the same payment again is refused with the node's own reason, verbatim.
    match offer(&outbox, &strict) {
        Err(SubmitError::Rejected(reason)) => assert_eq!(reason, "NullifierConflict"),
        other => panic!("expected the node's refusal, got {other:?}"),
    }
    assert!(outbox.exists(), "a refusal leaves the outbox alone");
    assert!(store_a.spent_nullifiers().is_empty(), "and records no spend");

    // ---- A block carries the payment. The pool is emptied by the block, the nullifier is spent at height 11.
    let (block11, _) = mine(&mut rig, &mut h, &mut chain, a.address().pk, [11u8; 32]);
    assert_eq!(block11.body.payments.len(), 1, "the template carried the pending payment");
    let st = payment_status(&rig, &p1.wire);
    assert_eq!((st.state, st.included_height, st.tip_height), (tari_rpc::AgcPaymentState::AgcPaymentIncluded as i32, 11, 11));
    assert_eq!(st.spent_by, tari_rpc::AgcSpentBy::This as i32, "the block holds exactly these bytes");
    // ⭐ Story 16.6 (D-803 2c): not asked, no evidence; asked, the evidence of the node's own kept block, and a test recomputes it.
    assert!(st.block_hash.is_empty() && st.header.is_empty(), "evidence is served only when asked");
    {
        let ev = payment_status_with_evidence(&rig, &p1.wire);
        assert_eq!((ev.included_height, ev.position_list, ev.position), (11, 0, 0), "the one payment of block 11 is at position 0 of the one-input list");
        let (header, rest) = AgcBlock::decode_header(&ev.header).unwrap();
        assert!(rest.is_empty());
        assert_eq!(header.hash_for_network(NET).as_slice(), ev.block_hash.as_slice(), "the header's bytes hash to the served block hash");
        assert_eq!(ev.block_hash, accepted_hash(&rig, 11), "and that is the node's own block 11");
        let ids = block11.body.transaction_ids_for_network(NET).unwrap();
        assert_eq!(ev.payment_ids, ids.iter().flat_map(|i| i.as_slice().to_vec()).collect::<Vec<u8>>());
        assert_eq!(header.body_root, block11.body.body_root_for_network(NET, 0).unwrap(), "the header carries the body root the preimage hashes to");
        // The wallet's own id function (it has no node code) names the same id as the node's at that position.
        assert_eq!(wallet::evidence::transaction_id(NET.as_byte(), &p1.wire).as_slice(), &ev.payment_ids[..32]);
    }

    // ⭐ The city counter moved by EXACTLY `owed`: not the fee, not the value, not an approximation.
    let after = city_counter(&rig, CITY);
    assert_eq!(after - before, u128::from(p1.statement.owed));
    // And the wallet's own read of it, over the transport, agrees.
    assert_eq!(strict.city_counter(CITY).unwrap().demurrage_in, after);
    // Story 11.3: the wallet's cap figures are exactly the ones the node's route serves (its stored epoch_cap and claimed_in_epoch), and the
    // headroom is their difference; `available` is the node's own derivation and is never below the cap's tenfold base.
    let raw = rig.rt.block_on(rig.client.clone().get_agc_city_counter(tari_rpc::AgcCityCounterRequest { city: CITY })).unwrap().into_inner();
    let cap = strict.city_counter(CITY).unwrap().cap.expect("the node reports its cap figures");
    assert_eq!((cap.epoch_cap.to_string(), cap.claimed_in_epoch.to_string(), cap.available.to_string()), (raw.epoch_cap, raw.claimed_in_epoch, raw.available));
    assert_eq!(cap.cap_epoch.is_some(), raw.cap_open);
    assert_eq!(cap.headroom(), cap.epoch_cap.saturating_sub(cap.claimed_in_epoch));

    // Story 10.6: the wallet's own read of the term decision (`GrpcTransport::term`, over the wire, with messages it declares itself) is the node's:
    // no seal on a fresh chain, the next boundary 300 epochs on, the city at its genesis rate, and nothing to warn about or refuse.
    let raw = rig.rt.block_on(rig.client.clone().get_agc_term(tari_rpc::AgcTermRequest { with_city: true, city: CITY })).unwrap().into_inner();
    let view = strict.term(Some(CITY)).expect("the node serves the term read");
    assert_eq!((view.tip_height, view.tip_epoch, view.term, view.next_boundary), (raw.tip_height, raw.tip_epoch, raw.term, raw.next_boundary));
    assert_eq!((view.sealed, view.complete, view.named_for_removal.len(), view.removed.len()), (false, false, 0, 0));
    assert_eq!(view.epochs_to_boundary, 300 - u64::from(view.tip_epoch));
    let c = view.city.expect("the asked city");
    assert_eq!((c.city, c.removed_epoch, c.named_for_removal), (CITY, None, false));
    assert_eq!(c.annual_rate.to_string(), raw.city.unwrap().annual_rate);
    assert_eq!(wallet::term::check_city(CITY, &view), Ok(wallet::term::CityNotice::Fine));
    assert!(strict.term(None).unwrap().city.is_none(), "no city asked, none answered");
    assert!(matches!(strict.term(Some(4_000_000)), Err(wallet::submit::TransportError::Rejected(_))), "a city on no roster is the caller's question");

    // ---- DW-232: in the tip block (depth 0) is not safe to forget. `confirm` says NotYet and the file stays.
    assert_eq!(confirm(&outbox, &strict, &mut store_a).unwrap(), Confirmation::NotYet);
    assert!(outbox.exists() && store_a.spent_nullifiers().is_empty());
    assert_eq!(confirm(&outbox, &relaxed, &mut store_a).unwrap(), Confirmation::NotYet, "depth 0 is shallower than the 2 this transport asks");

    // ---- DOUBLE SPEND, on the chain: the same note again, as a different transaction (fresh randomness: the same nullifier,
    // different bytes) is refused with the node's reason, and the wallet's store is untouched.
    let loser = build_from(&mut h, &a, &store_a, &a_notes, &prover, b.pair_address().clone(), 100 * COIN, epoch);
    assert_eq!(loser.nullifier, p1.nullifier, "the same note, so the same nullifier");
    assert_ne!(loser.wire, p1.wire, "but a different transaction");
    let loser_path = dir.path().join("outbox").join("loser.agcpay");
    loser.write_to(&loser_path).unwrap();
    match offer(&loser_path, &strict) {
        Err(SubmitError::Rejected(reason)) => assert_eq!(reason, "NullifierAlreadySpent"),
        other => panic!("expected the node's refusal, got {other:?}"),
    }
    assert!(loser_path.exists() && store_a.spent_nullifiers().is_empty());
    // DW-271: asked about the LOSER's bytes, the node says the note is spent, and by a DIFFERENT payment.
    let st = payment_status(&rig, &loser.wire);
    assert_eq!((st.state, st.included_height), (tari_rpc::AgcPaymentState::AgcPaymentIncluded as i32, 11));
    assert_eq!(st.spent_by, tari_rpc::AgcSpentBy::Other as i32);

    // ---- An unreachable node leaves the payment on disk and says so.
    let dead = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        GrpcTransport::new(&l.local_addr().unwrap().to_string()).unwrap()
    };
    assert!(matches!(offer(&loser_path, &dead), Err(SubmitError::Unreachable(_))));
    assert!(loser_path.exists());

    // ---- Two more blocks: now the payment is 2 deep. The relaxed transport forgets it; the strict one still will not.
    let (block12, _) = mine(&mut rig, &mut h, &mut chain, a.address().pk, [12u8; 32]);
    let (block13, _) = mine(&mut rig, &mut h, &mut chain, a.address().pk, [13u8; 32]);
    assert!(block12.body.payments.is_empty() && block13.body.payments.is_empty(), "a mined payment left the pool");
    assert_eq!(confirm(&outbox, &strict, &mut store_a).unwrap(), Confirmation::NotYet, "2 deep is nowhere near 1,440");
    assert!(outbox.exists());
    // ⭐ Story 21.9: however deep the node says, the wallet moves nothing until its OWN scan has recorded the payment's outputs.
    assert!(matches!(confirm(&outbox, &relaxed, &mut store_a).unwrap(), Confirmation::Held(why) if why.contains("own scan has no record of it")));
    assert!(outbox.exists() && store_a.spent_nullifiers().is_empty());
    // A scans through the ROUTES: block 11 lists the nullifier, and the note is spent at that height, on no one's word about the payment.
    // ⭐ Story 3.7: it finds its change on the way, and its tree agrees with the node's root at the new tip.
    let report_a = scan::sync(&mut store_a, &key_a, &mut local_source(&node), &mut h).expect("A scans");
    assert_eq!(store_a.spend_mark(&p1.nullifier), Some(wallet::store::SpendMark::At(11)));
    assert_eq!(confirm(&outbox, &relaxed, &mut store_a).unwrap(), Confirmation::Included);
    // Story 16.6 (D-803 2a): the payment left the outbox for the ARCHIVE, with the evidence the live node served (which the wallet checked); it is not deleted.
    assert!(!outbox.exists(), "the payment leaves the outbox only once the spend is on disk");
    let archived = wallet::archive::list(&wallet::submit::archive_dir_of(&outbox), Some(&store_a.local_key().expect("the wallet's local key"))).unwrap();
    assert_eq!(archived.len(), 1, "{archived:?}");
    assert_eq!((archived[0].outcome.as_str(), archived[0].height), ("included", Some(11)));
    let record: serde_json::Value = serde_json::from_str(&archived_record(&archived[0].path.with_extension("json"), &store_a)).unwrap();
    assert_eq!(record["claims"][0]["evidence_state"], "consistent", "the live node's evidence checks in the wallet, with no node code");
    assert_eq!(store_a.spent_nullifiers().len(), 1);
    // The change note, and the three coinbases that matured into the tree in blocks 11 to 13 (public notes: the route serves them, the mirror does not).
    assert_eq!(report_a.found.len(), 4, "{:?}", report_a.messages());
    let change_found = report_a.found.iter().find(|f| f.commitment == p1.change_note.commitment).expect("A's change is found");
    assert_eq!(change_found.amount, p1.change_note.amount);
    assert_eq!(store_a.tree_verified_height(), Some(chain.blocks.len() as u64));
    assert_eq!(store_a.tree_root(&mut h).unwrap(), Some(chain.tree.root()));
    // The payment that LOST: the note is spent by the chain (the nullifier is the note's), so confirm resolves it and does not wait for
    // ever, but DW-271: it says SUPERSEDED, never Included. (Before Story 3.3d this line asserted `Included`: that was the defect.)
    assert_eq!(confirm(&loser_path, &relaxed, &mut store_a).unwrap(), Confirmation::Superseded);
    assert!(!loser_path.exists(), "a payment that can never be mined leaves the outbox");
    assert_eq!(wallet::archive::list(&wallet::submit::archive_dir_of(&loser_path), None).unwrap().len(), 2, "and is archived, not deleted");
    assert_eq!(store_a.spent_nullifiers().len(), 1, "one note, one recorded spend");

    // ---- B's scanner finds B's note; A's scanner finds A's change.
    let tip = chain.blocks.len() as u64;
    let key_b = ScanKey::from_keys(&b).unwrap();
    // ⭐ Story 9.5: B reads the node ONLY through its routes. First a source that serves public notes only (what a node that predates
    // Story 9.5 would be): it finds nothing of B's and the store remembers the blocks were read that way. Then the real source: the wallet
    // rolls back to the mark, scans those blocks again through pass 1 and pass 2, and finds the payment A sent.
    let mut route = local_source(&node);
    let skipped = scan::sync(&mut store_b, &key_b, &mut PublicOnly(local_source(&node)), &mut h).expect("B scans, public only");
    assert!(skipped.encrypted_outputs_skipped && skipped.found.is_empty(), "{:?}", skipped.messages());
    assert_eq!(store_b.public_only_from(), Some(1));
    let report_b = scan::sync(&mut store_b, &key_b, &mut route, &mut h).expect("B scans through the routes");
    assert_eq!(report_b.rescanned_from, Some(1), "the blocks read for public notes only are read again: {:?}", report_b.messages());
    assert!(!report_b.encrypted_outputs_skipped && store_b.public_only_from().is_none());
    assert_eq!(report_b.found.len(), 1, "{:?}", report_b.messages());
    assert_eq!((report_b.found[0].height, report_b.found[0].amount), (11, 100 * COIN));
    let b_notes = store_b.notes().unwrap();
    assert_eq!(b_notes.len(), 1);
    assert_eq!(b_notes[0].commitment, p1.recipient_commitment);
    assert_eq!(store_b.last_scanned_height(), tip);
    // Story 22.3: the wallet draws the payment's slot at random, so the recipient's leaf is the block's second or third (the matured coinbase holds the first); the role is read
    // by commitment from the node's tree, never from a position.
    let b_leaf = b_notes[0].leaf_index.expect("its leaf");
    let first = chain.blocks[10].first_index;
    assert!(b_leaf == first + 1 || b_leaf == first + 2, "its leaf is one of the payment's two slots: {b_leaf} after {first}");
    assert_eq!(chain.tree.get(0, b_leaf), p1.recipient_commitment, "the node's tree holds the recipient's commitment at that leaf");
    assert_routes_match_the_mirror(&rig, &chain, &node);

    // The mirror stays as the INDEPENDENT check: a fresh wallet of A's keys reading the mirror finds the same change note (the mirror serves no public notes,
    // so only the encrypted one) at the same leaf the route's scan found it at.
    let mut store_a_mirror = new_store(dir.path(), "a-mirror.agcw", &seed_a, &a);
    let via_mirror = scan::sync(&mut store_a_mirror, &key_a, &mut MirrorSource(&chain), &mut h).expect("A scans the mirror");
    assert_eq!(via_mirror.found.len(), 1);
    assert_eq!(via_mirror.found[0].commitment, change_found.commitment);
    assert_eq!(via_mirror.found[0].leaf_index, change_found.leaf_index);

    // ---- A's change is spendable: a second payment from it (only it) is built, accepted by the node, and mined.
    let change: Vec<Note> = store_a.notes().unwrap().into_iter().filter(|n| n.commitment == p1.change_note.commitment).collect();
    assert_eq!(change.len(), 1);
    assert!(change[0].leaf_index.is_some());
    let p3 = build_from(&mut h, &a, &store_a, &change, &prover, b.pair_address().clone(), COIN, epoch_of(14));
    let p3_path = dir.path().join("p3.agcpay");
    p3.write_to(&p3_path).unwrap();
    offer(&p3_path, &strict).expect("the node accepts a payment spending the change note");
    let (block14, _) = mine(&mut rig, &mut h, &mut chain, a.address().pk, [14u8; 32]);
    assert_eq!(block14.body.payments.len(), 1);
    assert_eq!(city_counter(&rig, CITY) - before, u128::from(p1.statement.owed) + u128::from(p3.statement.owed));

    // ⭐ Story 3.7 + Story 14.8a: a TWO-input payment from the wallet's own tree. A scans block 14 (through the routes), holds seven coinbase notes of about the
    // same size and no note covers more than one of them, so a payment larger than the largest note is built by the two-input circuit (793 B, 1,593 B with a handshake), both notes
    // proved under the ONE root of the wallet's tree, offered through the route (status first), accepted by the node and carried in its own body list.
    scan::sync(&mut store_a, &key_a, &mut local_source(&node), &mut h).expect("A scans the new tip");
    assert_eq!(store_a.tree_verified_height(), Some(chain.blocks.len() as u64));
    let held = store_a.unspent_notes(&mut h, a.spend_key()).unwrap();
    let largest = held.iter().map(|n| n.amount).max().unwrap();
    let want = largest + largest / 2;
    let plan = submit::plan_spend(Some(CITY), None, b.pair_address().clone(), want, epoch_of(15)).unwrap();
    let look = |n: &Note| n.leaf_index.and_then(|i| store_a.membership(&mut Hasher::new().unwrap(), i).ok());
    let prover2 = PinnedProver::pinned().expect("the pinned prover").for_circuit(Circuit::Two);
    let built = wallet::send::build_payment_excluding(&mut h, &a, &mut Payer::new(), &held, &[], &look, &plan.request, &prover, &prover2).expect("a two-input payment is built");
    let two = match built {
        BuiltPlonk::Two(t) => t,
        BuiltPlonk::One(_) => panic!("no single note covers {want}: the two-input circuit must be the one used"),
    };
    assert_eq!(two.wire.len(), WIRE_LEN_TWO_FIRST);
    let two_path = route::outbox_file(&dir.path().join("outbox"), &two.wire);
    std::fs::create_dir_all(two_path.parent().unwrap()).unwrap();
    wallet::send::write_wire(&two.wire, &two_path).unwrap();
    assert_eq!(route::pending_nullifiers(&dir.path().join("outbox"), None).unwrap().len(), 2, "both of its notes are pending in the outbox");
    assert_eq!(route::offer_file(&two_path, &strict, None).expect("the node accepts a two-input payment"), route::Offered::Accepted);
    assert_eq!(route::offer_file(&two_path, &strict, None).expect("and a retry is told it is pending"), route::Offered::AlreadyPending);
    let (block15, _) = mine(&mut rig, &mut h, &mut chain, a.address().pk, [15u8; 32]);
    assert_eq!(block15.body.two_input_payments.len(), 1, "the two-input payment rides its own list");
    scan::sync(&mut store_a, &key_a, &mut local_source(&node), &mut h).expect("A scans the block that carries it");
    assert_eq!(store_a.tree_verified_height(), Some(chain.blocks.len() as u64), "the wallet's tree takes both lists' leaves, in leaf order, and agrees with the node");
    assert_eq!(store_a.tree_root(&mut h).unwrap(), Some(chain.tree.root()));
}

/// ⭐ **Story 9.2 (D-131): a wallet finds the miner's coinbase notes THROUGH THE ROUTE of a live node, then spends one.** The real node
/// side runs in process behind a TCP socket (as above); the wallet reads it only through `GrpcChainSource` (`GetAgcPublicNotes`) and
/// `scan::sync`, with no mirror and no hand-added note. It checks what the route serves against the test's own mirror of the chain (the
/// node-derived coinbase amounts, the leaf indices, the tree), that a second wallet finds nothing of this one's, that the I-10 cap holds
/// over the wire (the cap is served, the cap plus one is refused), and that a note the scan found builds a payment the node ACCEPTS and mines.
#[test]
#[ignore = "builds a REAL PLONK payment: needs the pinned prover assets (AGC_PLONK_DIR); run with --include-ignored where Go and the Ignition files exist (DW-834)"]
fn a_wallet_finds_the_miners_coinbase_through_the_route_of_a_live_node_and_spends_it() {
    let allow = vec![
        GrpcMethod::GetVersion,
        GrpcMethod::SubmitAgcPayment,
        GrpcMethod::GetAgcPaymentStatus,
        GrpcMethod::GetAgcPublicNotes,
        GrpcMethod::GetAgcEncryptedOutputs,
        GrpcMethod::GetAgcCiphertexts,
    ];
    let mut rig = start_node(allow);
    let dir = tempfile::tempdir().unwrap();
    let mut h = Hasher::new().unwrap();
    let prover = PinnedProver::pinned().expect("the pinned PLONK prover assets (AGC_PLONK_DIR, DW-834)");
    let (seed_a, a) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let (seed_b, b) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let mut store_a = new_store(dir.path(), "a.agcw", &seed_a, &a);
    let mut store_b = new_store(dir.path(), "b.agcw", &seed_b, &b);
    let genesis_hash: Field = rig.driver.hash_at(0).unwrap().expect("genesis").as_slice().try_into().unwrap();
    let mut chain = Chain::new(&mut h, genesis_hash);

    // A mines blocks 1..=6. Block k's coinbase enters the tree at block k + 2 (maturity), as leaf k - 1: blocks 1..=4 have matured.
    for height in 1..=6u64 {
        mine(&mut rig, &mut h, &mut chain, a.address().pk, [height as u8; 32]);
    }
    let node = rig.addr.to_string();

    // The route, over the wire: the cap is served and the cap plus one is refused, with the maximum in the message.
    let t = GrpcTransport::new(&node).unwrap();
    let page = t.public_notes(0, 256).expect("exactly the cap is served");
    assert_eq!((page.tip.height, page.max_range, page.blocks.len()), (6, 256, 7));
    match t.public_notes(0, 257) {
        Err(wallet::submit::TransportError::Unreachable(m)) => assert!(m.contains("256") && m.contains("ask again in pieces"), "{m}"),
        other => panic!("expected the range refusal, got {other:?}"),
    }
    assert!(t.public_notes(0, u64::MAX).is_err(), "an unbounded range is refused, not served");

    // A's wallet reads the node ONLY through the route.
    let key_a = ScanKey::from_keys(&a).unwrap();
    let mut source = local_source(&node);
    let report = scan::sync(&mut store_a, &key_a, &mut source, &mut h).expect("A scans through the route");
    assert!(!report.encrypted_outputs_skipped, "the route serves encrypted outputs too (Story 9.5)");
    // Story 24.7a P6: pass 1 lists every leaf of the chain (the four matured coinbases, as placeholders it drops), and none is MALFORMED: a placeholder carries no
    // handshake trailer to be read, so the trailer counter (the old model's per-output epk check) stays at zero.
    assert_eq!(report.stats.outputs, 4, "pass 1 saw every leaf of the chain: the four matured coinbases, as placeholders it drops");
    assert_eq!(report.stats.malformed, 0);
    assert_eq!(report.blocks_scanned, 6);
    assert_eq!(report.found.len(), 4, "blocks 1..=4 have matured: {:?}", report.messages());
    for (i, f) in report.found.iter().enumerate() {
        let k = i as u64 + 1; // the block that mined it
        let rec = chain.coinbases[(k - 1) as usize];
        assert_eq!((f.height, f.leaf_index, f.amount), (k + MATURITY, k, rec.amount), "coinbase {k}: the node-derived amount, its leaf");
    }
    // Each stored note opens the commitment the node's tree holds at its leaf (the mirror checked the tree against `note_root`).
    let notes = store_a.notes().unwrap();
    assert_eq!(notes.len(), 4);
    for n in &notes {
        assert!(n.verify(&mut h).unwrap());
        let i = n.leaf_index.unwrap();
        assert_eq!(chain.tree.get(0, i), n.commitment, "leaf {i}");
        assert_eq!(n.stamp, epoch_of(i + 1), "stamped with the epoch of the block that mined it");
    }
    // Another wallet finds nothing of A's.
    let key_b = ScanKey::from_keys(&b).unwrap();
    let rb = scan::sync(&mut store_b, &key_b, &mut local_source(&node), &mut h).expect("B scans");
    assert_eq!((rb.blocks_scanned, rb.found.len()), (6, 0));
    assert!(store_b.notes().unwrap().is_empty());

    // The tip moves; the next sync reads only the new blocks and finds the next two coinbases.
    for height in 7..=8u64 {
        mine(&mut rig, &mut h, &mut chain, a.address().pk, [height as u8; 32]);
    }
    let again = scan::sync(&mut store_a, &key_a, &mut source, &mut h).expect("A scans again");
    assert_eq!((again.blocks_scanned, again.found.len(), again.rolled_back_to), (2, 2, None));
    assert_eq!(store_a.notes().unwrap().len(), 6);

    // ⭐ A spends a note its scan found: built from the store, accepted by the node, mined.
    let sk = *a.spend_key();
    let held = store_a.unspent_notes(&mut h, &sk).unwrap();
    assert_eq!(held.len(), 6);
    let p = build_from(&mut h, &a, &store_a, &held, &prover, b.pair_address().clone(), 100 * COIN, epoch_of(9));
    let path = dir.path().join("p.agcpay");
    p.write_to(&path).unwrap();
    offer(&path, &GrpcTransport::new(&node).unwrap()).expect("the node accepts a payment spending a note the scan found");
    let (block9, _) = mine(&mut rig, &mut h, &mut chain, a.address().pk, [9u8; 32]);
    assert_eq!(block9.body.payments.len(), 1, "and a block carries it");
    let st = payment_status(&rig, &p.wire);
    assert_eq!((st.state, st.included_height), (tari_rpc::AgcPaymentState::AgcPaymentIncluded as i32, 9));
}

/// ⭐ **Story 4.8 (T3): the load generator's builder, on a live node.** The same code `examples/agc_load.rs` runs (the module is included by path, not copied): ONE scan of the
/// node by the wallet's own `GrpcChainSource`, then 8 REAL pair-key payments (1,551 B each: a first payment to a recipient) from 8 DISTINCT notes, offered to the node through the wallet's transport, all 8 accepted into the pool
/// and carried by ONE block. A stock past its window is refused by name before it is offered, and the fan-out's premise (a payment to oneself gives two notes the scan finds)
/// is checked on the chain after that block.
#[test]
#[ignore = "builds REAL PLONK payments: needs the pinned prover assets (AGC_PLONK_DIR); run with --include-ignored where Go and the Ignition files exist (DW-834)"]
fn agc_load_builds_eight_payments_from_eight_distinct_notes_in_one_scan_and_a_node_accepts_all_eight_in_one_block() {
    #[path = "../../examples/agc_chain/mod.rs"]
    #[allow(dead_code)]
    mod agc_chain;
    use agc_chain::load::{build_stock, candidates, check_fresh, Amount, StockSpec};

    let allow = vec![
        GrpcMethod::GetVersion,
        GrpcMethod::SubmitAgcPayment,
        GrpcMethod::GetAgcPaymentStatus,
        GrpcMethod::GetAgcPublicNotes,
        GrpcMethod::GetAgcEncryptedOutputs,
        GrpcMethod::GetAgcCiphertexts,
    ];
    let mut rig = start_node(allow);
    let dir = tempfile::tempdir().unwrap();
    let mut h = Hasher::new().unwrap();
    // A fixed seed: `agc_load` re-derives its prover threads' keys from the store's own entropy.
    let a = Keys::from_entropy(&[7u8; 16], agc_constants::Network::LocalNet, &mut h).unwrap();
    let mut store_a = new_store(dir.path(), "a.agcw", &[7u8; 16], &a);
    let genesis_hash: Field = rig.driver.hash_at(0).unwrap().expect("genesis").as_slice().try_into().unwrap();
    let mut chain = Chain::new(&mut h, genesis_hash);
    // Blocks 1..=12: block k's coinbase enters the tree at block k + 2, so blocks 1..=10 have matured: ten distinct notes.
    for height in 1..=12u64 {
        mine(&mut rig, &mut h, &mut chain, a.address().pk, [height as u8; 32]);
    }
    let node = rig.addr.to_string();
    let key_a = ScanKey::from_keys(&a).unwrap();
    let scanned = scan::sync(&mut store_a, &key_a, &mut local_source(&node), &mut h).expect("one scan");
    assert_eq!(scanned.found.len(), 10, "{:?}", scanned.messages());

    let cands = candidates(&mut h, &a, &store_a, None, EPOCH_LEN, MATURITY, 12).expect("the wallet's notes with their paths");
    assert_eq!(cands.len(), 10, "ten distinct unspent mature notes");
    let epoch = epoch_of(13);
    let spec = StockSpec { payments: 8, amount: Amount::HalfOfNote, city: CITY, epoch, threads: 2 };
    // More than the notes held is refused by name, before a prover starts.
    let too_many = StockSpec { payments: 11, ..spec.clone() };
    let e = build_stock(&store_a.entropy().unwrap(), a.pair_address().clone(), &cands, &too_many, 12, &"00".repeat(32), EPOCH_LEN, &dir.path().join("refused")).unwrap_err();
    assert!(e.contains("only 10 distinct unspent"), "{e}");
    let tip_hash = hex_of(&chain.blocks.last().unwrap().hash);
    let index = build_stock(&store_a.entropy().unwrap(), a.pair_address().clone(), &cands, &spec, 12, &tip_hash, EPOCH_LEN, &dir.path().join("stock")).expect("eight real payments");
    assert_eq!(index.payments.len(), 8);
    assert!(index.payments.iter().all(|p| p.wire_bytes == wallet::pair_pay::WIRE_LEN_FIRST), "every payment is a one-input FIRST payment (a fresh `Payer` per payment): 1,551 B");
    let distinct: std::collections::HashSet<_> = index.payments.iter().map(|p| p.nullifier.clone()).collect();
    assert_eq!(distinct.len(), 8, "eight DISTINCT notes: eight distinct nullifiers");

    // A stock past its epoch is refused by name before it is offered (the harness's check, here the function it runs).
    assert!(check_fresh(&index, 12).is_ok());
    let stale = check_fresh(&index, 19).unwrap_err();
    assert!(stale.starts_with("stale stock"), "{stale}");

    // All eight are accepted by the node and ONE block carries them all.
    let t = GrpcTransport::new(&node).unwrap();
    for p in &index.payments {
        offer(&p.file, &t).unwrap_or_else(|e| panic!("the node refused {}: {e:?}", p.file.display()));
    }
    let (block13, _) = mine(&mut rig, &mut h, &mut chain, a.address().pk, [13u8; 32]);
    assert_eq!(block13.body.payments.len(), 8, "one block carries all eight");

    // The fan-out's premise: each payment to oneself leaves two outputs the wallet's scan finds.
    let before = store_a.notes().unwrap().len();
    let again = scan::sync(&mut store_a, &key_a, &mut local_source(&node), &mut h).expect("A scans the block");
    let outputs_found = again.found.iter().filter(|f| f.height == 13).count();
    // block 13 also matures block 11's coinbase into the tree (maturity 2): 16 payment outputs + 1 coinbase
    assert_eq!(outputs_found, 17, "two outputs for each of the eight payments, plus block 11's coinbase: {:?}", again.messages());
    assert_eq!(again.messages().iter().filter(|m| m.starts_with("Found a payment")).count(), 17);
    assert!(store_a.notes().unwrap().len() >= before + 16);
}

fn hex_of(f: &Field) -> String {
    f.iter().map(|b| format!("{b:02x}")).collect()
}

/// **Story 9.2, the window boundary.** `GrpcChainSource` reads the route [`PUBLIC_NOTES_WINDOW`] blocks at a time and reloads when a
/// height leaves its window. A chain taller than one window is the normal case (a day is 1,440 blocks at 60 s), so a scan must cross the boundary
/// and still read every block once and find every note at its own leaf with its node-derived amount, past the boundary as before it.
#[test]
fn a_scan_through_the_route_crosses_the_window_boundary_and_misses_no_block() {
    let mut rig = start_node(vec![
        GrpcMethod::GetVersion,
        GrpcMethod::GetAgcPublicNotes,
        GrpcMethod::GetAgcEncryptedOutputs,
        GrpcMethod::GetAgcCiphertexts,
    ]);
    let dir = tempfile::tempdir().unwrap();
    let mut h = Hasher::new().unwrap();
    let (seed_a, a) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let mut store_a = new_store(dir.path(), "a.agcw", &seed_a, &a);
    let genesis_hash: Field = rig.driver.hash_at(0).unwrap().expect("genesis").as_slice().try_into().unwrap();
    let mut chain = Chain::new(&mut h, genesis_hash);

    // The first window a scan asks for is [1, 1 + W); two blocks past its end put the scan into the second window.
    let tip = PUBLIC_NOTES_WINDOW + 3;
    for height in 1..=tip {
        mine(&mut rig, &mut h, &mut chain, a.address().pk, [(height % 251) as u8; 32]);
    }
    let node = rig.addr.to_string();
    let key_a = ScanKey::from_keys(&a).unwrap();
    let report = scan::sync(&mut store_a, &key_a, &mut local_source(&node), &mut h).expect("A scans through the route");
    assert_eq!(report.blocks_scanned, tip, "every block read once");
    assert_eq!(report.found.len() as u64, tip - MATURITY, "every matured coinbase found: {:?}", report.messages());
    for (i, f) in report.found.iter().enumerate() {
        let k = i as u64 + 1; // the block that mined it
        let rec = chain.coinbases[(k - 1) as usize];
        // Story 16.38: leaf 0 is the network's first leaf, so the coinbase of block `k` is leaf `k`.
        assert_eq!((f.height, f.leaf_index, f.amount), (k + MATURITY, k, rec.amount), "coinbase {k}: its block, its leaf, its amount");
    }
    assert!(report.found.iter().any(|f| f.height > PUBLIC_NOTES_WINDOW + 1), "notes past the first window are found");
    for n in store_a.notes().unwrap() {
        assert_eq!(chain.tree.get(0, n.leaf_index.unwrap()), n.commitment, "the node's tree holds it at that leaf");
    }
}

/// **Story 21.18, against a real node.** Every block this node mined, past a header window's end, passes the wallet's chain check: the headers served by
/// `GetAgcHeaderRange` hash to the block hashes, follow from the compiled-in genesis, and commit to the note tree the wallet builds. The same node read as
/// another network's is said to be that, and a node that does not allow the method is scanned as before and said so.
#[test]
fn story_21_18_a_real_nodes_chain_passes_the_wallets_header_check() {
    let reads = vec![GrpcMethod::GetVersion, GrpcMethod::GetAgcPublicNotes, GrpcMethod::GetAgcEncryptedOutputs, GrpcMethod::GetAgcCiphertexts];
    let mut allow = reads.clone();
    allow.push(GrpcMethod::GetAgcHeaderRange);
    let mut rig = start_node(allow);
    let dir = tempfile::tempdir().unwrap();
    let mut h = Hasher::new().unwrap();
    let (seed_a, a) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let genesis_hash: Field = rig.driver.hash_at(0).unwrap().expect("genesis").as_slice().try_into().unwrap();
    assert_eq!(genesis_hash, wallet::chain::genesis_id(agc_constants::Network::LocalNet));
    let mut chain = Chain::new(&mut h, genesis_hash);
    let tip = wallet::grpc::HEADER_WINDOW + 3;
    for height in 1..=tip {
        mine(&mut rig, &mut h, &mut chain, a.address().pk, [(height % 251) as u8; 32]);
    }
    let node = rig.addr.to_string();
    let key_a = ScanKey::from_keys(&a).unwrap();

    let mut store = new_store(dir.path(), "a.agcw", &seed_a, &a);
    let report = scan::sync(&mut store, &key_a, &mut local_source(&node), &mut h).expect("A scans a real node's chain");
    assert_eq!((report.blocks_scanned, report.headers_checked), (tip, tip), "every block checked against its header");
    assert_eq!(report.chain_unchecked, None);
    assert_eq!(report.tip_age.map(|(h, _)| h), Some(tip));
    let line = wallet::chain::tip_age_line(&GrpcTransport::new(&node).unwrap().with_network(agc_constants::Network::LocalNet), agc_constants::Network::LocalNet);
    assert!(line.as_ref().is_ok_and(|l| l.starts_with(&format!("The newest block, {tip}, is dated"))), "{line:?}");

    // The same node, read as MainNet's.
    let mut other = new_store(dir.path(), "wrong.agcw", &seed_a, &a);
    let mut source = wallet::grpc::GrpcChainSource::new(&node).unwrap().with_network(agc_constants::Network::MainNet);
    let e = scan::sync(&mut other, &key_a, &mut source, &mut h).expect_err("the wrong network");
    assert!(e.error.to_string().contains("genesis is not MainNet's: check --network"), "{}", e.error);
    assert_eq!(other.last_scanned_height(), 0);

    // A node that does not allow the method: scanned as before, and said.
    let mut older = start_node(reads);
    let mut older_chain = Chain::new(&mut h, genesis_hash);
    for height in 1..=3u64 {
        mine(&mut older, &mut h, &mut older_chain, a.address().pk, [height as u8; 32]);
    }
    let mut store = new_store(dir.path(), "older.agcw", &seed_a, &a);
    let report = scan::sync(&mut store, &key_a, &mut local_source(&older.addr.to_string()), &mut h).expect("an older node is not an error");
    assert_eq!((report.blocks_scanned, report.headers_checked), (3, 0));
    assert!(report.chain_unchecked.is_some(), "{:?}", report.messages());
}

/// Story 14.8a: mines one block on `rig` (template, merge-mining proof of work, `SubmitAgcBlock`) and returns the kept bytes, with no mirror (a branch
/// built on another node, or a block after a reorg the mirror did not follow).
fn mine_bytes(rig: &mut Rig, pk: Field, tag_field: [u8; 32]) -> Vec<u8> {
    let mut cb = pk.to_vec();
    cb.extend_from_slice(&tag_field);
    let template = rig.driver.build_template(cb, TEMPLATE_HEADER_BYTES).expect("a template");
    let native = AgcBlock::from_bytes(&template.block_bytes).unwrap();
    let proto = tari_rpc::AgcBlock::try_from(&native).unwrap();
    let height = proto.header.as_ref().unwrap().height;
    let mm_hash = merge_mining_hash_of(&proto, NET).unwrap();
    let (pow_data, _) = build_pow(&rig.rules, height, mm_hash, MoneroTemplate::canned().unwrap()).unwrap();
    let mined = with_pow_data(proto, pow_data).unwrap();
    rig.rt.block_on(rig.client.submit_agc_block(mined)).expect("the node accepts the mined block");
    rig.driver.block_bytes_at(height).unwrap().expect("the node kept the block")
}

/// ⭐ **Story 14.8a: a REAL two-input payment through one live node.** Two coinbase notes of one wallet, a payment above either: the wallet's DEFAULT
/// send falls back to the two-input payment (793 B, or 1,593 B as a first payment) (the canonical pair order), proved by the pinned `agc_prover -circuit two`. It is submitted over
/// `SubmitAgcPayment` (dispatched by its exact length), held pending, and a one-input spend of either note is refused by the pool as a conflict; a
/// block carries it in the sixth list; both tuples move the city's counter by exactly their `owed`; a one-input payment re-spending either note is
/// refused by the chain; the reverse direction too (a note a one-input payment spent cannot be one of a two-input pair). Then a heavier branch from
/// a second node reorgs both blocks away (the counter and the nullifiers go back, the payment returns to the pool), and the next block re-applies it.
/// D-811 §1: this test is `#[ignore]`d (pinned prover assets); the committed-fixture version is Story 14.9's.
#[test]
#[ignore = "builds REAL PLONK payments: needs the pinned prover assets (AGC_PLONK_DIR); run with --include-ignored where Go and the Ignition files exist (DW-834)"]
fn story_14_8a_a_real_two_input_payment_is_submitted_mined_double_spent_both_ways_and_reorged() {
    use tari_core::validation::payment::TwoInputPayment;
    use wallet::{plonk::prover::Circuit, send::build_payment_excluding};
    let allow = vec![GrpcMethod::GetVersion, GrpcMethod::SubmitAgcPayment, GrpcMethod::GetAgcPaymentStatus, GrpcMethod::GetAgcCityCounter, GrpcMethod::GetAgcCityCounters];
    let mut rig = start_node(allow.clone());
    let mut twin = start_node(allow);
    let mut h = Hasher::new().unwrap();
    let one = PinnedProver::pinned().expect("the pinned PLONK prover assets (AGC_PLONK_DIR, DW-834)");
    let two = PinnedProver::pinned().expect("the pinned PLONK prover assets").for_circuit(Circuit::Two);
    let (_, a) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let (_, b) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let genesis_hash: Field = rig.driver.hash_at(0).unwrap().expect("genesis").as_slice().try_into().unwrap();
    let mut chain = Chain::new(&mut h, genesis_hash);
    // A mines blocks 1..=10 on the node; the twin takes the very same blocks.
    for height in 1..=10u64 {
        let (block, _) = mine(&mut rig, &mut h, &mut chain, a.address().pk, [height as u8; 32]);
        twin.driver.apply_block_bytes(block.to_bytes().unwrap()).expect("the twin follows");
    }
    let mut notes = Vec::new();
    for k in 1..=8u64 {
        let rec = chain.coinbases[(k - 1) as usize];
        let mut n = Note::new(&mut h, rec.pk, rec.amount, from_u64(k), epoch_of(k)).unwrap();
        n.leaf_index = Some(k);
        notes.push(n);
    }
    let epoch = epoch_of(11);
    let submit = |rig: &Rig, wire: &[u8]| -> Result<(), tonic::Status> {
        rig.rt.block_on(rig.client.clone().submit_agc_payment(tari_rpc::SubmitAgcPaymentRequest { payment: wire.to_vec() })).map(|_| ())
    };
    let status = |rig: &Rig, nf: &Field| -> tari_rpc::AgcPaymentStatusResponse {
        rig.rt.block_on(rig.client.clone().get_agc_payment_status(tari_rpc::AgcPaymentStatusRequest { nullifier: nf.to_vec(), payment: vec![], ..Default::default() })).unwrap().into_inner()
    };
    let send = |h: &mut Hasher, chain: &Chain, held: &[Note], amount: u64| -> BuiltPlonk {
        let look = |n: &Note| n.leaf_index.map(|i| chain.tree.membership(i));
        let plan = submit::plan_spend(Some(CITY), None, b.pair_address().clone(), amount, epoch).expect("a city is chosen");
        build_payment_excluding(h, &a, &mut Payer::new(), held, &[], &look, &plan.request, &one, &two).expect("a payment is built")
    };

    // ---- The default send: no single note pays, the pair does: a two-input payment (a first payment: 1,593 B), in the canonical order.
    let pair = [notes[0].clone(), notes[1].clone()];
    let amount = pair[0].amount.max(pair[1].amount) + pair[0].amount.min(pair[1].amount) / 2;
    let p2 = match send(&mut h, &chain, &pair, amount) {
        BuiltPlonk::Two(p) => p,
        BuiltPlonk::One(_) => panic!("no single note covers it: the two-input payment must be built"),
    };
    assert_eq!(p2.wire.len(), wallet::pair_pay::WIRE_LEN_TWO_FIRST, "a first payment to a recipient: 793 B and the 800 B handshake");
    let decoded = TwoInputPayment::from_wire_bytes(&p2.wire).expect("the node's codec reads the wallet's bytes");
    assert!(decoded.nullifiers_are_canonical());
    assert_eq!((u32::from(decoded.city_a), u32::from(decoded.city_b)), (CITY, CITY));
    let before = city_counter(&rig, CITY);

    // ---- Submit: dispatched by its exact length, held pending; a one-input spend of EITHER note is a pool conflict.
    submit(&rig, &p2.wire).expect("the node accepts a real two-input payment");
    assert_eq!(status(&rig, &decoded.nf_b).state, tari_rpc::AgcPaymentState::AgcPaymentPending as i32, "pending under either nullifier");
    for n in &pair {
        let single = match send(&mut h, &chain, std::slice::from_ref(n), COIN) {
            BuiltPlonk::One(p) => p,
            BuiltPlonk::Two(_) => unreachable!(),
        };
        let e = submit(&rig, &single.wire).expect_err("a pending conflict");
        // The refusal names the conflict first; later stories added the explanation after it (the payment is held beside the other one, never put in a block by this node).
        assert!(e.message().starts_with("NullifierConflict"), "{}", e.message());
    }

    // ---- Mined: the sixth list carries it; both tuples credit the city, each its own owed.
    let (block11, _) = mine(&mut rig, &mut h, &mut chain, a.address().pk, [11u8; 32]);
    assert_eq!((block11.body.payments.len(), block11.body.two_input_payments.len()), (0, 1));
    assert_eq!(city_counter(&rig, CITY) - before, u128::from(decoded.owed_a) + u128::from(decoded.owed_b));
    assert_eq!(status(&rig, &decoded.nf_a).state, tari_rpc::AgcPaymentState::AgcPaymentIncluded as i32);

    // ---- Across the lists, in history: a one-input payment re-spending either note is refused by the chain.
    for n in &pair {
        let again = match send(&mut h, &chain, std::slice::from_ref(n), COIN) {
            BuiltPlonk::One(p) => p,
            BuiltPlonk::Two(_) => unreachable!(),
        };
        assert_eq!(submit(&rig, &again.wire).expect_err("spent").message(), "NullifierAlreadySpent");
    }
    // And the reverse: a note a one-input payment spent cannot be one of a two-input pair.
    let first = match send(&mut h, &chain, std::slice::from_ref(&notes[2]), COIN) {
        BuiltPlonk::One(p) => p,
        BuiltPlonk::Two(_) => unreachable!(),
    };
    submit(&rig, &first.wire).expect("a one-input payment of note 2");
    let (block12, _) = mine(&mut rig, &mut h, &mut chain, a.address().pk, [12u8; 32]);
    assert_eq!(block12.body.payments.len(), 1);
    let pair2 = [notes[2].clone(), notes[3].clone()];
    let amount2 = pair2[0].amount.max(pair2[1].amount) + pair2[0].amount.min(pair2[1].amount) / 2;
    let second = match send(&mut h, &chain, &pair2, amount2) {
        BuiltPlonk::Two(p) => p,
        BuiltPlonk::One(_) => panic!("a pair"),
    };
    assert_eq!(submit(&rig, &second.wire).expect_err("note 2 is spent").message(), "NullifierAlreadySpent");

    // ---- A reorg: the twin mines a heavier branch from height 10 (three empty blocks); the node switches to it.
    let branch: Vec<Vec<u8>> = (0..3u8).map(|i| mine_bytes(&mut twin, b.address().pk, [0xB0 + i; 32])).collect();
    let old = vec![block11.to_bytes().unwrap(), block12.to_bytes().unwrap()];
    rig.driver.choose_fork_bytes(10, branch.clone()).expect("the heavier branch is chosen");
    rig.driver.reorg_or_restore_bytes(10, branch, old).expect("the node reorgs to the twin's branch");
    assert_eq!(city_counter(&rig, CITY), before, "both tuples' credits went back with the block");
    assert_eq!(
        status(&rig, &decoded.nf_a).state,
        tari_rpc::AgcPaymentState::AgcPaymentPending as i32,
        "the two-input payment is unspent again and back in the pool"
    );
    // ---- Re-applied: the next block carries it again, and the city is credited again.
    let reapplied = AgcBlock::from_bytes(&mine_bytes(&mut rig, a.address().pk, [14u8; 32])).unwrap();
    assert_eq!(reapplied.body.two_input_payments.len(), 1, "the re-added payment is mined again");
    assert_eq!(reapplied.body.two_input_payments[0].nullifiers(), decoded.nullifiers());
    // Exact, so a double credit fails (review of Story 14.8a): the two tuples plus whatever one-input payment the reorg also put back and this block
    // re-mined (block 12's), each credited once.
    let one_input_back: u128 = reapplied.body.payments.iter().filter(|p| u32::from(p.city) == CITY).map(|p| u128::from(p.owed)).sum();
    assert_eq!(city_counter(&rig, CITY) - before, u128::from(decoded.owed_a) + u128::from(decoded.owed_b) + one_input_back);
    assert_eq!(status(&rig, &decoded.nf_b).state, tari_rpc::AgcPaymentState::AgcPaymentIncluded as i32);
}

// ---- Story 14.9: the fixture generator ------------------------------------------------------------------------------------------------

/// The directory the Story 14.9 fixture is committed in (`AGC_FIXTURE_OUT` overrides it, for a scratch run).
fn story_14_9_fixture_dir() -> std::path::PathBuf {
    match std::env::var_os("AGC_FIXTURE_OUT").filter(|d| !d.is_empty()) {
        Some(d) => std::path::PathBuf::from(d),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("../../base_layer/core/tests/data/story_14_9"),
    }
}

fn pin_of(name: &str) -> String {
    let pins = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../toolchain/pins.env")).expect("toolchain/pins.env");
    pins.lines().find_map(|l| l.strip_prefix(&format!("{name}="))).unwrap_or_else(|| panic!("{name} is not in pins.env")).trim().to_string()
}

/// ⭐ **Story 14.9 (D-811, DW-835, DW-838): writes the committed fixture that `tari_core`'s non-ignored `story_14_9` test replays.** On an in-process LocalNet
/// node A mines blocks 1..=10 (the 10th opens epoch 1; blocks 1..=8 have matured), then the wallet builds, through the pinned `agc_prover`, FOUR payments to the
/// roster city 7 for block 11: a one-input payment of coinbase 1 and a second of the SAME note (the double spend, other randomness), and a two-input payment of
/// two other coinbases and a second of the same pair. Nothing is added to a state by a seam: the replay test opens a fresh state and applies these bytes.
///
/// Regenerate (proofs are randomised, so the payment files and `SHA256SUMS` change on every run; the blocks change too, because the miner's
/// timestamps are the wall clock):
///   `cd node && AGC_PLONK_DIR=$HOME/.agc-plonk cargo test --release -p agc_node --no-default-features --lib write_the_story_14_9_fixture -- --ignored --nocapture --test-threads=1`
#[test]
#[ignore = "writes the story 14.9 fixture: needs AGC_PLONK_DIR (the pinned prover assets)"]
fn write_the_story_14_9_fixture() {
    use sha2::{Digest, Sha256};
    use tari_core::validation::payment::{PaymentTransaction, TwoInputPayment};
    let allow = vec![GrpcMethod::GetVersion, GrpcMethod::SubmitAgcPayment, GrpcMethod::GetAgcPaymentStatus, GrpcMethod::GetAgcCityCounter, GrpcMethod::GetAgcPublicNotes, GrpcMethod::GetAgcEncryptedOutputs, GrpcMethod::GetAgcCiphertexts, GrpcMethod::GetViewTags];
    let mut rig = start_node(allow);
    let dir = tempfile::tempdir().unwrap();
    let mut h = Hasher::new().unwrap();
    let prover = PinnedProver::pinned().expect("the pinned PLONK prover assets (AGC_PLONK_DIR)");
    let prover2 = PinnedProver::pinned().expect("the pinned prover").for_circuit(Circuit::Two);
    let (seed_a, a) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let (_, b) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let mut store_a = new_store(dir.path(), "a.agcw", &seed_a, &a);
    let genesis_hash: Field = rig.driver.hash_at(0).unwrap().expect("genesis").as_slice().try_into().unwrap();
    assert_eq!(genesis_hash, tari_core::blocks::genesis_block::agc_genesis_id(NET), "the node's genesis is the LocalNet genesis id");
    let mut chain = Chain::new(&mut h, genesis_hash);
    for height in 1..=10u64 {
        mine(&mut rig, &mut h, &mut chain, a.address().pk, [height as u8; 32]);
    }
    let node = rig.addr.to_string();
    let key_a = ScanKey::from_keys(&a).unwrap();
    scan::sync(&mut store_a, &key_a, &mut local_source(&node), &mut h).expect("A scans through the routes");
    assert_eq!(store_a.tree_verified_height(), Some(10));
    let notes = store_a.unspent_notes(&mut h, a.spend_key()).unwrap();
    assert_eq!(notes.len(), 8, "blocks 1..=8 have matured");
    let epoch = epoch_of(11);

    // One-input: the first note, twice (same nullifier, fresh randomness).
    let first = [notes[0].clone()];
    let one = build_from(&mut h, &a, &store_a, &first, &prover, b.pair_address().clone(), 100 * COIN, epoch);
    let one_double = build_from(&mut h, &a, &store_a, &first, &prover, b.pair_address().clone(), 100 * COIN, epoch);
    assert_eq!(one.nullifier, one_double.nullifier);
    assert_ne!(one.wire, one_double.wire);

    // Two-input: the other seven notes, an amount no single one covers; twice (the same pair is chosen, so the nullifiers repeat).
    let rest: Vec<Note> = notes[1..].to_vec();
    let largest = rest.iter().map(|n| n.amount).max().unwrap();
    let want = largest + largest / 2;
    let plan = submit::plan_spend(Some(CITY), None, b.pair_address().clone(), want, epoch).unwrap();
    let look = |n: &Note| n.leaf_index.and_then(|i| store_a.membership(&mut Hasher::new().unwrap(), i).ok());
    let mut two_payment = || match wallet::send::build_payment_excluding(&mut h, &a, &mut Payer::new(), &rest, &[], &look, &plan.request, &prover, &prover2).expect("a two-input payment is built") {
        BuiltPlonk::Two(t) => t.wire,
        BuiltPlonk::One(_) => panic!("no single note covers {want}"),
    };
    let two = two_payment();
    let two_double = two_payment();
    assert_eq!((two.len(), two_double.len()), (WIRE_LEN_TWO_FIRST, WIRE_LEN_TWO_FIRST));
    assert_ne!(two, two_double);

    // What the replay test is told, read back from the wire (the consensus bytes), never from the builder.
    let one_tx = PaymentTransaction::from_wire_bytes(&one.wire).unwrap();
    let one_dbl = PaymentTransaction::from_wire_bytes(&one_double.wire).unwrap();
    let two_tx = TwoInputPayment::from_wire_bytes(&two).unwrap();
    let two_dbl = TwoInputPayment::from_wire_bytes(&two_double).unwrap();
    assert_eq!(one_tx.nullifier, one_dbl.nullifier);
    assert_eq!(two_tx.nullifiers(), two_dbl.nullifiers());
    assert!(one_tx.owed > 0 && two_tx.owed_a > 0 && two_tx.owed_b > 0, "age 1: every tuple owes");
    assert_eq!((u32::from(one_tx.city), u32::from(two_tx.city_a), u32::from(two_tx.city_b)), (CITY, CITY, CITY));

    // Write: length-prefixed blocks, the four payments, the manifest, the sums.
    let out = story_14_9_fixture_dir();
    std::fs::create_dir_all(&out).unwrap();
    let mut blocks = Vec::new();
    for height in 1..=10u64 {
        let bytes = rig.driver.block_bytes_at(height).unwrap().expect("the node kept the block");
        blocks.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        blocks.extend_from_slice(&bytes);
    }
    std::fs::write(out.join("blocks.bin"), &blocks).unwrap();
    std::fs::write(out.join("payment_one.bin"), &one.wire).unwrap();
    std::fs::write(out.join("payment_one_double.bin"), &one_double.wire).unwrap();
    std::fs::write(out.join("payment_two.bin"), &two).unwrap();
    std::fs::write(out.join("payment_two_double.bin"), &two_double).unwrap();
    let manifest = serde_json::json!({
        "story": "14.9",
        "network": "localnet",
        "genesis_id": hex::encode(genesis_hash),
        "blocks": 10,
        "payment_height": 11,
        "payment_epoch": epoch,
        "city": CITY,
        "one_input": { "len": one.wire.len(), "nullifier": hex::encode(one_tx.nullifier), "owed": one_tx.owed, "fee": one_tx.fee },
        "two_input": { "len": two.len(), "nullifier_a": hex::encode(two_tx.nf_a), "nullifier_b": hex::encode(two_tx.nf_b),
                       "owed_a": two_tx.owed_a, "owed_b": two_tx.owed_b, "fee": two_tx.fee },
        "prover_pin": { "AGC_PROVER_SHA256": pin_of("AGC_PROVER_SHA256"), "PLONK_PK_SHA256": pin_of("PLONK_PK_SHA256"), "PLONK_VK_SHA256": pin_of("PLONK_VK_SHA256"),
                        "PLONK2_PK_SHA256": pin_of("PLONK2_PK_SHA256"), "PLONK2_VK_SHA256": pin_of("PLONK2_VK_SHA256") },
        "regenerate": "cd node && AGC_PLONK_DIR=$HOME/.agc-plonk cargo test --release -p agc_node --no-default-features --lib write_the_story_14_9_fixture -- --ignored --nocapture --test-threads=1",
    });
    std::fs::write(out.join("manifest.json"), serde_json::to_string_pretty(&manifest).unwrap() + "\n").unwrap();
    let mut sums = String::new();
    for name in ["blocks.bin", "manifest.json", "payment_one.bin", "payment_one_double.bin", "payment_two.bin", "payment_two_double.bin"] {
        let digest = Sha256::digest(std::fs::read(out.join(name)).unwrap());
        sums.push_str(&format!("{}  {name}\n", hex::encode(digest)));
    }
    std::fs::write(out.join("SHA256SUMS"), sums).unwrap();
    println!("story 14.9 fixture written to {}", out.display());
}

/// **Story 26.10: the payment of the genesis manifest's scripted chain** (`tari_core`, `chain_storage/agc_state/kats.rs`). The chain's one genesis leaf is
/// a note of 1,000 coins stamped epoch 0; this builds, through the pinned prover, the payment of 100 coins that spends it in epoch 1 (the boundary block), so
/// `owed` is above zero, to the city the kat names. Prints the `leaf` and `payment` lines of `blocks/genesis_kat_vectors/apply.txt` (a fresh wallet each run, so
/// both lines change together).
///   `cd node && AGC_PLONK_DIR=$HOME/.agc-plonk cargo test --release -p agc_node --no-default-features --lib write_the_story_26_10_payment -- --ignored --nocapture`
#[test]
#[ignore = "prints the committed vectors: needs AGC_PLONK_DIR (the pinned prover assets)"]
fn write_the_story_26_10_payment() {
    use tari_core::validation::payment::PaymentTransaction;
    const KAT_CITY: u32 = 16_716;
    let mut h = Hasher::new().unwrap();
    let prover = PinnedProver::pinned().expect("the pinned PLONK prover assets (AGC_PLONK_DIR)");
    let (_, a) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let (_, b) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let mut note = Note::new(&mut h, a.address().pk, 1_000 * COIN, from_u64(0x2610), 0).unwrap();
    note.leaf_index = Some(0);
    let mut tree = Tree::new(&mut h);
    tree.insert(&mut h, 0, note.commitment);
    let look = |_: &Note| Some(tree.membership(0));
    let plan = submit::plan_spend(Some(KAT_CITY), None, b.pair_address().clone(), 100 * COIN, 1).unwrap();
    let built = build_payment(&mut h, &a, &mut Payer::new(), std::slice::from_ref(&note), &[], &look, &plan.request, &prover).expect("a payment is built");
    let tx = PaymentTransaction::from_wire_bytes(&built.wire).unwrap();
    assert!(tx.owed > 0 && tx.epoch == 1 && u32::from(tx.city) == KAT_CITY && tx.root == tree.root());
    println!("leaf {}", hex::encode(note.commitment));
    println!("payment {}", hex::encode(&built.wire));
}

// ---- Story 16.37: the fixture generator for the cross-network replay test ---------------------------------------------------------------

/// ⭐ **Story 16.37 (D-823, DW-874, DW-1024), re-made by Story 16.38 (D-824 section 1): writes the committed fixture that `tari_core`'s `story_16_37` test replays on all three
/// networks.** On an in-process LocalNet node, one wallet's address mines blocks 1..=7 (blocks 1..=5 have matured, so the wallet holds five coinbase notes at leaves 1 to 5; leaf 0
/// is the network's first leaf). For EACH of the three networks (LocalNet, TestNet, MainNet) the wallet then builds, through the pinned prover, a one-input and a two-input payment
/// proved against THAT network's own note tree: the five notes at the same leaves under that network's first leaf (`agc_constants::agc_network_leaf`, which the node's test holds to its
/// own derivation). Every coinbase note is the same on every network (same key, same heights, same epoch 0; `story_16_37` proves it chain by chain), so a network's tree differs from
/// another's only in leaf 0. The payments CLAIM EPOCH 0 (a statement names a root, an epoch and a nullifier, no network). ⛔ Test data only: no format, circuit or rule changes.
/// Regenerate (proofs are randomised):
///   `cd node && AGC_PLONK_DIR=$HOME/.agc-plonk cargo test --release -p agc_node --no-default-features --lib write_the_story_16_37_fixture -- --ignored --nocapture --test-threads=1`
#[test]
#[ignore = "writes the story 16.37 fixture: needs AGC_PLONK_DIR (the pinned prover assets)"]
fn write_the_story_16_37_fixture() {
    use sha2::{Digest, Sha256};
    use tari_core::validation::payment::{PaymentTransaction, TwoInputPayment};
    let allow = vec![GrpcMethod::GetVersion, GrpcMethod::SubmitAgcPayment, GrpcMethod::GetAgcPaymentStatus, GrpcMethod::GetAgcCityCounter, GrpcMethod::GetAgcPublicNotes, GrpcMethod::GetAgcEncryptedOutputs, GrpcMethod::GetAgcCiphertexts, GrpcMethod::GetViewTags];
    let mut rig = start_node(allow);
    let dir = tempfile::tempdir().unwrap();
    let mut h = Hasher::new().unwrap();
    let prover = PinnedProver::pinned().expect("the pinned PLONK prover assets (AGC_PLONK_DIR)");
    let prover2 = PinnedProver::pinned().expect("the pinned prover").for_circuit(Circuit::Two);
    let (seed_a, a) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let (_, b) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let mut store_a = new_store(dir.path(), "a.agcw", &seed_a, &a);
    let genesis_hash: Field = rig.driver.hash_at(0).unwrap().expect("genesis").as_slice().try_into().unwrap();
    let mut chain = Chain::new(&mut h, genesis_hash);
    let mined_blocks = 7u64;
    for height in 1..=mined_blocks {
        mine(&mut rig, &mut h, &mut chain, a.address().pk, [height as u8; 32]);
    }
    let node = rig.addr.to_string();
    let key_a = ScanKey::from_keys(&a).unwrap();
    scan::sync(&mut store_a, &key_a, &mut local_source(&node), &mut h).expect("A scans through the routes");
    let notes = store_a.unspent_notes(&mut h, a.spend_key()).unwrap();
    assert_eq!(notes.len() as u64, mined_blocks - MATURITY, "blocks 1..=5 have matured");
    assert!(notes.iter().all(|n| n.leaf_index.is_some_and(|i| (1..=5).contains(&i))), "the five notes sit at leaves 1 to 5 (leaf 0 is the network's)");
    let epoch = epoch_of(mined_blocks + 1);
    assert_eq!(epoch, 0, "the payments claim epoch 0, which is every network's first epoch");
    let largest = notes.iter().map(|n| n.amount).max().unwrap();
    let want = largest + largest / 2;
    let plan = submit::plan_spend(Some(CITY), None, b.pair_address().clone(), want, epoch).unwrap();
    let plan_one = submit::plan_spend(Some(CITY), None, b.pair_address().clone(), 100 * COIN, epoch).unwrap();

    let out = match std::env::var_os("AGC_FIXTURE_OUT").filter(|d| !d.is_empty()) {
        Some(d) => std::path::PathBuf::from(d),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("../../base_layer/core/tests/data/story_16_37"),
    };
    std::fs::create_dir_all(&out).unwrap();
    // The files of an earlier shape (one pair, made on LocalNet only) are gone: a stale one would be read as the LocalNet pair.
    for old in ["payment_one.bin", "payment_two.bin"] {
        let _ = std::fs::remove_file(out.join(old));
    }
    let mut per_network = serde_json::Map::new();
    let mut files = vec!["manifest.json".to_string(), "miner_pk.bin".to_string()];
    for (name, net) in [("localnet", agc_constants::Network::LocalNet), ("testnet", agc_constants::Network::TestNet), ("mainnet", agc_constants::Network::MainNet)] {
        // This network's tree at the height the payments are proved against: its first leaf, then the five coinbase notes at leaves 1 to 5.
        let mut tree = Tree::new(&mut h);
        tree.insert(&mut h, 0, agc_constants::agc_network_leaf(net));
        for n in &notes {
            tree.insert(&mut h, n.leaf_index.unwrap(), n.commitment);
        }
        if net == agc_constants::Network::LocalNet {
            assert_eq!(tree.root(), chain.tree.root(), "LocalNet: the mirror's tree is the node's own at this height");
        }
        let look = |n: &Note| n.leaf_index.map(|i| tree.membership(i));
        let exclude = store_a.award_pks().unwrap();
        let one = build_payment(&mut h, &a, &mut Payer::new(), &[notes[0].clone()], &exclude, &look, &plan_one.request, &prover).expect("a one-input payment is built");
        let two = match wallet::send::build_payment_excluding(&mut h, &a, &mut Payer::new(), &notes[1..], &[], &look, &plan.request, &prover, &prover2).expect("a two-input payment is built") {
            BuiltPlonk::Two(t) => t.wire,
            BuiltPlonk::One(_) => panic!("no single note covers {want}"),
        };
        assert_eq!(two.len(), WIRE_LEN_TWO_FIRST);
        let one_tx = PaymentTransaction::from_wire_bytes(&one.wire).unwrap();
        let two_tx = TwoInputPayment::from_wire_bytes(&two).unwrap();
        assert_eq!((one_tx.epoch, two_tx.epoch), (0, 0));
        assert_eq!((one_tx.root, two_tx.root), (tree.root(), tree.root()), "{name}: both are proved against this network's own root");
        std::fs::write(out.join(format!("payment_one_{name}.bin")), &one.wire).unwrap();
        std::fs::write(out.join(format!("payment_two_{name}.bin")), &two).unwrap();
        files.push(format!("payment_one_{name}.bin"));
        files.push(format!("payment_two_{name}.bin"));
        per_network.insert(
            name.to_string(),
            serde_json::json!({
                "root": hex::encode(tree.root()),
                "one_input": { "len": one.wire.len(), "nullifier": hex::encode(one_tx.nullifier), "owed": one_tx.owed },
                "two_input": { "len": two.len(), "nullifier_a": hex::encode(two_tx.nf_a), "nullifier_b": hex::encode(two_tx.nf_b) },
            }),
        );
    }
    std::fs::write(out.join("miner_pk.bin"), a.address().pk).unwrap();
    let manifest = serde_json::json!({
        "story": "16.37, re-made by 16.38",
        "made_on": "localnet (the coinbase notes); each network's payments are proved against that network's own tree of its first leaf and these notes",
        "blocks_mined": mined_blocks,
        "leaves_in_the_tree": notes.len(),
        "first_leaf_at": 0,
        "payment_epoch": epoch,
        "networks": per_network,
        "prover_pin": { "AGC_PROVER_SHA256": pin_of("AGC_PROVER_SHA256"), "PLONK_PK_SHA256": pin_of("PLONK_PK_SHA256"), "PLONK_VK_SHA256": pin_of("PLONK_VK_SHA256"),
                        "PLONK2_PK_SHA256": pin_of("PLONK2_PK_SHA256"), "PLONK2_VK_SHA256": pin_of("PLONK2_VK_SHA256") },
        "regenerate": "cd node && AGC_PLONK_DIR=$HOME/.agc-plonk cargo test --release -p agc_node --no-default-features --lib write_the_story_16_37_fixture -- --ignored --nocapture --test-threads=1",
    });
    std::fs::write(out.join("manifest.json"), serde_json::to_string_pretty(&manifest).unwrap() + "\n").unwrap();
    let mut sums = String::new();
    for name in files {
        sums.push_str(&format!("{}  {name}\n", hex::encode(Sha256::digest(std::fs::read(out.join(&name)).unwrap()))));
    }
    std::fs::write(out.join("SHA256SUMS"), sums).unwrap();
    println!("story 16.37 fixture written to {}", out.display());
}

// ---- Story 21.8 (D-835, finding T10): a pruning node and a payment below its floor ------------------------------------------------

/// The height the payments of this story are mined at. Above `ROOT_WINDOW_LEN` on purpose: a node's rewind floor is 0 until the root window first evicts
/// (tip 1,641), and from then it is the tip less 1,440; only a payment this high is whole at 1,440 below the tip and a record at 1,441.
const PRUNED_PAID_AT: u64 = 211;

/// The committed REAL payments (pair-key: one input and two inputs, first payments) and a second spend of the same coins for each, proved for block [`PRUNED_PAID_AT`] by the pinned prover
/// (`write_the_story_21_8_fixture`). Only the payments are committed: the blocks below them pay [`pruned_miner`], so the test mines them itself and
/// they give the same note roots every time.
macro_rules! story_21_8 {
    ($name:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/story_21_8/", $name)) as &'static [u8]
    };
}

/// The fixed, worthless wallet that mines those blocks and whose coins the payments spend.
fn pruned_miner(h: &mut Hasher) -> ([u8; 32], Keys) {
    let entropy = [0x21u8; 32];
    let keys = Keys::from_entropy(&entropy, agc_constants::Network::LocalNet, h).unwrap();
    (entropy, keys)
}

struct PrunedChain {
    rig: Rig,
    one: &'static [u8],
    one_double: &'static [u8],
    two: &'static [u8],
    two_double: &'static [u8],
}

/// A REAL pruning chain in process: the real host (LMDB, the kept-block files, the real verifier, `prune_proofs` on), blocks 1..=210 mined as
/// `SubmitAgcBlock` takes them, the two real payments mined together in block 211, and nothing more (the caller mines on to the depth it wants).
fn pruning_chain_with_two_payments() -> PrunedChain {
    let allow = vec![
        GrpcMethod::GetVersion,
        GrpcMethod::GetAgcPaymentStatus,
        GrpcMethod::GetAgcPublicNotes,
        GrpcMethod::GetAgcEncryptedOutputs,
        GrpcMethod::GetAgcCiphertexts,
        GrpcMethod::GetViewTags,
    ];
    let mut rig = start_node_with(allow, true);
    mine_to(&mut rig, PRUNED_PAID_AT - 1);
    let (one, two) = (story_21_8!("payment_one.bin"), story_21_8!("payment_two.bin"));
    let regenerate = "the fixture no longer fits this tree's chain: regenerate with write_the_story_21_8_fixture";
    rig.driver.submit_payment(one.to_vec(), vec![127, 0, 0, 1]).expect(regenerate);
    rig.driver.submit_two_input_payment(two.to_vec(), vec![127, 0, 0, 1]).expect(regenerate);
    let block = AgcBlock::from_bytes(&mine_empty(&mut rig, PRUNED_PAID_AT)).unwrap();
    assert_eq!((block.header.height, block.body.payments.len(), block.body.two_input_payments.len()), (PRUNED_PAID_AT, 1, 1));
    PrunedChain { rig, one, one_double: story_21_8!("payment_one_double.bin"), two, two_double: story_21_8!("payment_two_double.bin") }
}

/// Mines block `height`, paying [`pruned_miner`]; it carries whatever the pool holds.
fn mine_empty(rig: &mut Rig, height: u64) -> Vec<u8> {
    let (_, keys) = pruned_miner(&mut Hasher::new().unwrap());
    mine_bytes(rig, keys.address().pk, [(height % 251) as u8; 32])
}

/// Writes the committed fixture of this story:
///   `cd node && AGC_PLONK_DIR=$HOME/.agc-plonk cargo test --release -p agc_node --no-default-features --lib write_the_story_21_8_fixture -- --ignored --test-threads=1`
#[test]
#[ignore = "writes the story 21.8 fixture: needs AGC_PLONK_DIR (the pinned prover assets)"]
fn write_the_story_21_8_fixture() {
    let allow = vec![GrpcMethod::GetVersion, GrpcMethod::GetAgcPublicNotes, GrpcMethod::GetAgcEncryptedOutputs, GrpcMethod::GetAgcCiphertexts, GrpcMethod::GetViewTags];
    let mut rig = start_node(allow);
    let dir = tempfile::tempdir().unwrap();
    let mut h = Hasher::new().unwrap();
    let prover = PinnedProver::pinned().expect("the pinned PLONK prover assets (AGC_PLONK_DIR)");
    let prover2 = PinnedProver::pinned().expect("the pinned prover").for_circuit(Circuit::Two);
    let (entropy, a) = pruned_miner(&mut h);
    let (_, b) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let mut store = new_store(dir.path(), "a.agcw", &entropy, &a);
    mine_to(&mut rig, PRUNED_PAID_AT - 1);
    scan::sync(&mut store, &ScanKey::from_keys(&a).unwrap(), &mut local_source(&rig.addr.to_string()), &mut h).expect("A scans");
    assert_eq!(store.tree_verified_height(), Some(PRUNED_PAID_AT - 1));
    let notes = store.unspent_notes(&mut h, a.spend_key()).unwrap();
    let epoch = epoch_of(PRUNED_PAID_AT);
    let first = [notes[0].clone()];
    let one = build_from(&mut h, &a, &store, &first, &prover, b.pair_address().clone(), 100 * COIN, epoch);
    let one_double = build_from(&mut h, &a, &store, &first, &prover, b.pair_address().clone(), 100 * COIN, epoch);
    assert_eq!(one.nullifier, one_double.nullifier);
    let rest: Vec<Note> = notes[1..].to_vec();
    let largest = rest.iter().map(|n| n.amount).max().unwrap();
    let plan = submit::plan_spend(Some(CITY), None, b.pair_address().clone(), largest + largest / 2, epoch).unwrap();
    let look = |n: &Note| n.leaf_index.and_then(|i| store.membership(&mut Hasher::new().unwrap(), i).ok());
    let mut two_payment = || match wallet::send::build_payment_excluding(&mut h, &a, &mut Payer::new(), &rest, &[], &look, &plan.request, &prover, &prover2).expect("a two-input payment is built") {
        BuiltPlonk::Two(t) => t.wire,
        BuiltPlonk::One(_) => panic!("no single note covers the amount"),
    };
    let (two, two_double) = (two_payment(), two_payment());
    assert_eq!((two.len(), two_double.len()), (WIRE_LEN_TWO_FIRST, WIRE_LEN_TWO_FIRST));
    assert_eq!(two[32..96], two_double[32..96], "the same pair of coins");
    // DW-1083: a run that only exercises the writer (the CI prover job) sets `AGC_FIXTURE_OUT` and must not rewrite the committed files. Its own folder
    // there: the story 14.9 writer's file names are the same.
    let out = match std::env::var_os("AGC_FIXTURE_OUT").filter(|d| !d.is_empty()) {
        Some(d) => std::path::PathBuf::from(d).join("story_21_8"),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/story_21_8"),
    };
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("payment_one.bin"), &one.wire).unwrap();
    std::fs::write(out.join("payment_one_double.bin"), &one_double.wire).unwrap();
    std::fs::write(out.join("payment_two.bin"), &two).unwrap();
    std::fs::write(out.join("payment_two_double.bin"), &two_double).unwrap();
}

/// Mines until the tip is at `tip`.
fn mine_to(rig: &mut Rig, tip: u64) {
    let from = rig.driver.tip().unwrap().expect("a tip").height;
    for height in from + 1..=tip {
        mine_empty(rig, height);
    }
}

/// The node's answer about `wire`, asked by the nullifier at bytes 32..64 (either payment length).
fn status_of_wire(rig: &Rig, wire: &[u8], with_evidence: bool) -> tari_rpc::AgcPaymentStatusResponse {
    let request = tari_rpc::AgcPaymentStatusRequest { nullifier: wire[32..64].to_vec(), payment: wire.to_vec(), with_evidence };
    rig.rt.block_on(rig.client.clone().get_agc_payment_status(request)).expect("a status answer, never a fault").into_inner()
}

/// The wallet's own check of the evidence in a reply (the wallet has no node code).
fn wallet_checks(reply: &tari_rpc::AgcPaymentStatusResponse, wire: &[u8]) -> Result<wallet::evidence::Checked, String> {
    use wallet::evidence::{self as we, Evidence, Listed};
    let e = Evidence {
        block_hash: reply.block_hash.as_slice().try_into().map_err(|_| "no block hash".to_string())?,
        header: reply.header.clone(),
        payment_ids: reply.payment_ids.clone(),
        two_input_ids: reply.two_input_ids.clone(),
        coinbase: reply.coinbase.clone(),
        list_roots: reply.list_roots.clone(),
        position: reply.position,
        listed: match reply.position_list {
            0 => Listed::OneInput,
            1 => Listed::TwoInput,
            _ => Listed::NotInBlock,
        },
    };
    we::check(&e, wire, NET.as_byte())
}

fn shipped_transport(rig: &Rig) -> GrpcTransport {
    GrpcTransport::new(&rig.addr.to_string()).unwrap().with_network(agc_constants::Network::LocalNet)
}

/// ⭐ **Story 21.8, the failing test of the criteria.** A pruning node, a payment 1,441 blocks deep (one block below its floor): the node says `This`
/// for those bytes and `Other` for another payment of the same coin, serves the stripped-header evidence the wallet's check accepts, and the
/// shipped wallet (the real transport, the real depth of 1,440, its own scan THROUGH that node) archives the payment with that evidence.
#[test]
fn status_against_a_pruning_node_archives_a_payment_1441_blocks_deep() {
    use tari_core::blocks::agc_block::pruned::PRUNED_HEADER_BYTES;
    let started = Instant::now();
    let mut c = pruning_chain_with_two_payments();
    let paid_hash = c.rig.driver.hash_at(PRUNED_PAID_AT).unwrap().unwrap();
    mine_to(&mut c.rig, PRUNED_PAID_AT + 1_441);
    eprintln!("story 21.8: the chain of {} blocks was built in {:?}", PRUNED_PAID_AT + 1_441, started.elapsed());
    // The payments' block is below the floor: this node holds no whole block there and serves no header for it. Only the status answer reads its record.
    assert_eq!(c.rig.driver.pruning_floor().unwrap(), Some(PRUNED_PAID_AT + 1));
    assert_eq!(c.rig.driver.block_bytes_at(PRUNED_PAID_AT).unwrap(), None, "a record is never a block");
    assert!(c.rig.driver.header_bytes_at(PRUNED_PAID_AT).unwrap().is_none(), "and the stripped header is not the header service's");

    for (name, wire, double, list) in [("one-input", c.one, c.one_double, 0u32), ("two-input", c.two, c.two_double, 1)] {
        let r = status_of_wire(&c.rig, wire, true);
        assert_eq!((r.state, r.included_height), (tari_rpc::AgcPaymentState::AgcPaymentIncluded as i32, PRUNED_PAID_AT), "{name}");
        assert_eq!(r.spent_by, tari_rpc::AgcSpentBy::This as i32, "{name}: these bytes");
        assert_eq!(r.header.len(), PRUNED_HEADER_BYTES, "{name}: the stripped header");
        assert_eq!(r.block_hash, paid_hash.to_vec(), "{name}: of the chain's block");
        assert_eq!((r.position, r.position_list), (0, list), "{name}");
        let checked = wallet_checks(&r, wire).unwrap_or_else(|why| panic!("{name}: the wallet refuses the evidence: {why}"));
        assert!(checked.payment_placed && checked.block_hash_matches_header && checked.height == PRUNED_PAID_AT, "{name}: {checked:?}");
        // The answer without evidence says the same of the payment.
        assert_eq!(status_of_wire(&c.rig, wire, false).spent_by, tari_rpc::AgcSpentBy::This as i32, "{name}");
        // Another payment that spent the same coin(s).
        let other = status_of_wire(&c.rig, double, true);
        assert_eq!(other.spent_by, tari_rpc::AgcSpentBy::Other as i32, "{name}: the double spend");
        assert_eq!(other.position_list, 2, "{name}: it is not in the block");
        // The SAME statement under another proof is another transaction: not `This`.
        let mut reproved = wire.to_vec();
        *reproved.last_mut().unwrap() ^= 1;
        assert_eq!(status_of_wire(&c.rig, &reproved, false).spent_by, tari_rpc::AgcSpentBy::Other as i32, "{name}: another proof");
        // Wire sizes, for the record: what this node answered before (spent_by unknown, nothing else) and what it answers now.
        let before = tari_rpc::AgcPaymentStatusResponse { spent_by: tari_rpc::AgcSpentBy::Unknown as i32, state: r.state, included_height: r.included_height, tip_height: r.tip_height, safe_depth: r.safe_depth, ..Default::default() };
        eprintln!(
            "story 21.8: {name} status reply for a pruned height: before {} B; now {} B without evidence, {} B with it",
            prost::Message::encoded_len(&before),
            prost::Message::encoded_len(&status_of_wire(&c.rig, wire, false)),
            prost::Message::encoded_len(&r)
        );
    }

    // The shipped wallet. Its outbox holds both payments; it scans through the pruning node; both are 1,441 below the node's tip.
    let dir = tempfile::tempdir().unwrap();
    let mut h = Hasher::new().unwrap();
    let (entropy, keys) = pruned_miner(&mut h);
    let mut store = new_store(dir.path(), "w.agcw", &entropy, &keys);
    let outbox = dir.path().join("outbox");
    std::fs::create_dir_all(&outbox).unwrap();
    let (one_path, two_path) = (outbox.join("one.agcpay"), outbox.join("two.agcpay"));
    std::fs::write(&one_path, c.one).unwrap();
    std::fs::write(&two_path, c.two).unwrap();
    let node = c.rig.addr.to_string();
    scan::sync(&mut store, &ScanKey::from_keys(&keys).unwrap(), &mut local_source(&node), &mut h).expect("the wallet scans through the pruning node");
    let transport = shipped_transport(&c.rig);
    // One node.
    let settled = submit::settle_one(&one_path, &transport, &mut store).unwrap();
    assert_eq!(settled.confirmation, Confirmation::Included);
    assert!(!one_path.exists(), "archived");
    let archived = settled.archived_at.expect("archived");
    let record: serde_json::Value = serde_json::from_str(&archived_record(&archived.with_extension("json"), &store)).unwrap();
    assert_eq!(record["claims"][0]["evidence_state"], "consistent", "the pruning node's evidence checks in the wallet: {record}");
    // Story 22.11: `submit::settle_two` is gone (a second node is never asked about a payment), so the second payment is settled through the same shipped
    // wallet path again: a pruning node's claim for a payment below its floor is Included.
    let second = shipped_transport(&c.rig);
    let settled = submit::settle_one(&two_path, &second, &mut store).unwrap();
    assert_eq!(settled.confirmation, Confirmation::Included, "a pruning node's claim confirms a payment below its floor");
    assert!(!two_path.exists(), "archived");
    eprintln!("story 21.8: the whole test took {:?}", started.elapsed());
}

/// ⭐ **Story 21.8: where the floor and the needed depth meet.** The floor is the tip less 1,440 and a record is made strictly below it; the wallet needs
/// 1,440 below the tip. So at 1,439 the wallet waits; at 1,440 it is deep enough and the block is still whole (the full header); at 1,441 the block is
/// a record (the 155 B header). The same verdict and the same block hash on both sides.
#[test]
fn story_21_8_the_floor_and_the_needed_depth_meet_on_both_sides() {
    use tari_core::blocks::agc_block::pruned::PRUNED_HEADER_BYTES;
    use wallet::submit::{Inclusion, Transport};
    let mut c = pruning_chain_with_two_payments();
    let hash = c.rig.driver.hash_at(PRUNED_PAID_AT).unwrap().unwrap().to_vec();
    let transport = shipped_transport(&c.rig);
    for (depth, pruned, wanted) in [(1_439u64, false, Inclusion::NotYet), (1_440, false, Inclusion::Included), (1_441, true, Inclusion::Included)] {
        mine_to(&mut c.rig, PRUNED_PAID_AT + depth);
        assert_eq!(c.rig.driver.block_bytes_at(PRUNED_PAID_AT).unwrap().is_none(), pruned, "depth {depth}: whole or a record");
        for (wire, double) in [(c.one, c.one_double), (c.two, c.two_double)] {
            let r = status_of_wire(&c.rig, wire, true);
            assert_eq!(r.spent_by, tari_rpc::AgcSpentBy::This as i32, "depth {depth}");
            assert_eq!(r.header.len() == PRUNED_HEADER_BYTES, pruned, "depth {depth}: {} B of header", r.header.len());
            assert_eq!(r.block_hash, hash, "depth {depth}");
            assert!(wallet_checks(&r, wire).unwrap().payment_placed, "depth {depth}");
            assert_eq!(status_of_wire(&c.rig, double, false).spent_by, tari_rpc::AgcSpentBy::Other as i32, "depth {depth}");
        }
        let claim = transport.inclusion_report(c.one).unwrap();
        assert_eq!(claim.inclusion, wanted, "depth {depth}");
        if wanted == Inclusion::Included {
            assert!(matches!(claim.evidence, wallet::submit::EvidenceState::Consistent(..)), "depth {depth}: {:?}", claim.evidence);
        }
    }
}

/// ⭐ **Story 21.8: a record the node cannot stand behind.** The record file of the payments' block is damaged on disk in its header, in a payment's statement, in a
/// payment's `H(proof)`, cut short, and replaced by the record of another height. Each time the answer is `Unknown` with no evidence (never `Other`),
/// the call succeeds, and the node goes on. The honest record put back answers `This` again (the control).
#[test]
fn story_21_8_a_damaged_or_foreign_pruned_record_answers_unknown_and_serves_no_evidence() {
    use tari_core::blocks::agc_block::pruned::{PrunedBlock, PRUNED_HEADER_BYTES, PRUNED_MAGIC};
    let mut c = pruning_chain_with_two_payments();
    mine_to(&mut c.rig, PRUNED_PAID_AT + 1_442);
    let blocks_dir = c.rig._dir.path().join("agc_blocks");
    let file = |height: u64| blocks_dir.join(format!("{height:020}.agcpruned"));
    let honest = std::fs::read(file(PRUNED_PAID_AT)).expect("the pruned record of the payments' block");
    let another = std::fs::read(file(PRUNED_PAID_AT + 1)).expect("the pruned record of the next block");
    PrunedBlock::from_bytes(&honest).expect("it decodes");
    // The first payment's `H(proof)` follows the magic, the header, the coinbase (64 B) and the count (4 B); its statement follows that.
    let first_digest = PRUNED_MAGIC.len() + PRUNED_HEADER_BYTES + 64 + 4;
    let flipped = |at: usize| {
        let mut b = honest.clone();
        b[at] ^= 1;
        b
    };
    let damaged: Vec<(&str, Vec<u8>)> = vec![
        ("the header", flipped(PRUNED_MAGIC.len() + 2 + 8)),
        ("a payment's H(proof)", flipped(first_digest)),
        // The statement's last byte: a ciphertext's tag, every nullifier intact.
        ("a payment's statement", flipped(first_digest + 32 + tari_core::validation::payment::PAIR_STATEMENT_LEN - 1)),
        ("cut short", honest[..honest.len() - 1].to_vec()),
        ("another height's record", another),
    ];
    for (what, bytes) in damaged {
        std::fs::write(file(PRUNED_PAID_AT), bytes).unwrap();
        for wire in [c.one, c.one_double, c.two, c.two_double] {
            for with_evidence in [false, true] {
                let r = status_of_wire(&c.rig, wire, with_evidence);
                assert_eq!(r.state, tari_rpc::AgcPaymentState::AgcPaymentIncluded as i32, "{what}: the nullifier is still spent");
                assert_eq!(r.spent_by, tari_rpc::AgcSpentBy::Unknown as i32, "{what}: never This, never Other");
                assert!(r.block_hash.is_empty() && r.header.is_empty() && r.payment_ids.is_empty() && r.two_input_ids.is_empty(), "{what}: no evidence");
            }
        }
    }
    std::fs::write(file(PRUNED_PAID_AT), &honest).unwrap();
    assert_eq!(status_of_wire(&c.rig, c.one, true).spent_by, tari_rpc::AgcSpentBy::This as i32, "the honest record answers again");
    // No fault was raised: the node still takes a block.
    mine_to(&mut c.rig, PRUNED_PAID_AT + 1_443);
}

// ---- Story 21.13 (D-835): the lying node, on a real chain ----------------------------------------------------------------------------

/// Every test asks the SAME server about the SAME chain twice: once honest (the control) and once with one switch armed, then compares the two
/// answers whole. The calls go through the server's own methods, so the switches are met where a wallet's request meets them.
#[cfg(feature = "localnet-lying-node")]
mod story_21_13 {
    use tari_core::validation::payment::{PAIR_TWO_INPUT_WIRE_LEN, PAIR_WIRE_LEN};
    use tari_rpc::base_node_server::BaseNode;
    use tonic::{Request, Response, Status};

    use super::*;
    use crate::lying_node::{Liar, Lie, Recorder, REQUEST_LOG_FILE};

    struct Node {
        rt: tokio::runtime::Runtime,
        f: Fixture,
    }

    impl Node {
        /// A real host with `blocks` mined blocks (LocalNet's coinbase matures in 2, so blocks from height 3 carry a public note).
        fn mined(blocks: u64) -> Node {
            let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
            let guard = rt.enter();
            let allow = vec![
                GrpcMethod::GetAgcPublicNotes,
                GrpcMethod::GetAgcEncryptedOutputs,
                GrpcMethod::GetAgcCiphertexts,
                GrpcMethod::GetAgcHeaderRange,
                GrpcMethod::GetAgcPaymentStatus,
                GrpcMethod::GetAgcCityCounters,
                GrpcMethod::GetAgcCityCounter,
                GrpcMethod::GetAgcTerm,
                GrpcMethod::GetAgcCityKey,
                GrpcMethod::GetAgcFoundation,
                GrpcMethod::GetViewTags,
                GrpcMethod::GetAgcRange,
                GrpcMethod::GetAgcChainHealth,
                GrpcMethod::SubmitAgcPayment,
                GrpcMethod::SubmitAgcItem,
                GrpcMethod::GetAgcFounderCheckpoint,
            ];
            let f = fixture(true, true, allow);
            drop(guard);
            let node = Node { rt, f };
            (0..blocks).for_each(|_| node.mine());
            node
        }

        fn mine(&self) {
            let mut coinbase = vec![0u8; 64];
            coinbase[31] = 1;
            coinbase[32..].fill(1);
            self.mine_with(coinbase);
        }

        fn mine_with(&self, coinbase: Vec<u8>) {
            let driver = self.f.driver().expect("agc");
            let template = driver.build_template(coinbase, TEMPLATE_HEADER_BYTES).expect("a template");
            let proto = tari_rpc::AgcBlock::try_from(&AgcBlock::from_bytes(&template.block_bytes).unwrap()).unwrap();
            let height = proto.header.as_ref().unwrap().height;
            let mm_hash = merge_mining_hash_of(&proto, NET).unwrap();
            let (pow_data, _) = build_pow(&rules(), height, mm_hash, MoneroTemplate::canned().unwrap()).unwrap();
            let mined = with_pow_data(proto, pow_data).unwrap();
            self.call(self.f.server.submit_agc_block(Request::new(mined)));
        }

        fn call<T>(&self, answer: impl std::future::Future<Output = Result<Response<T>, Status>>) -> T {
            self.rt.block_on(answer).expect("an answer").into_inner()
        }

        fn arm(&mut self, lies: &[Lie]) {
            self.f.server.liar = Liar::new(lies.iter().copied(), None);
        }

        fn public_notes(&self) -> tari_rpc::AgcPublicNotesResponse {
            let ask = tari_rpc::AgcPublicNotesRequest { start_height: 0, end_height: 32 };
            self.call(self.f.server.get_agc_public_notes(Request::new(ask)))
        }

        fn encrypted(&self) -> tari_rpc::AgcEncryptedOutputsResponse {
            let ask = tari_rpc::AgcEncryptedOutputsRequest { start_height: 1, end_height: 32, cursor: None };
            self.call(self.f.server.get_agc_encrypted_outputs(Request::new(ask)))
        }

        fn headers(&self) -> tari_rpc::AgcHeaderRangeResponse {
            let ask = tari_rpc::AgcHeaderRangeRequest { start_height: 1, end_height: 32 };
            self.call(self.f.server.get_agc_header_range(Request::new(ask)))
        }

        fn status(&self, wire: &[u8], with_evidence: bool) -> tari_rpc::AgcPaymentStatusResponse {
            let ask = tari_rpc::AgcPaymentStatusRequest { nullifier: wire[32..64].to_vec(), payment: wire.to_vec(), with_evidence };
            self.call(self.f.server.get_agc_payment_status(Request::new(ask)))
        }

        fn counters(&self) -> tari_rpc::AgcCityCountersResponse {
            self.call(self.f.server.get_agc_city_counters(Request::new(tari_rpc::AgcCityCountersRequest { page: 0 })))
        }
    }

    /// The index of the first block that has a public note.
    fn first_noted(r: &tari_rpc::AgcPublicNotesResponse) -> usize {
        r.blocks.iter().position(|b| !b.notes.is_empty()).expect("a matured coinbase")
    }

    #[test]
    fn story_21_13_omit_output_drops_one_public_note_and_keeps_the_true_root() {
        let mut node = Node::mined(4);
        let honest = node.public_notes();
        node.arm(&[Lie::OmitOutput]);
        let bent = node.public_notes();
        let at = first_noted(&honest);
        let mut want = honest.clone();
        want.blocks[at].notes.remove(0);
        assert_eq!(bent, want);
        assert_eq!(bent.tip_note_root, honest.tip_note_root);
        assert_eq!(bent.blocks[at].output_count, honest.blocks[at].output_count, "the block still says it appended the leaf");
        node.arm(&[]);
        assert_eq!(node.public_notes(), honest, "the lie changed nothing in the node");
    }

    #[test]
    fn story_21_13_change_note_key_changes_one_pk_under_the_true_root() {
        let mut node = Node::mined(4);
        let honest = node.public_notes();
        node.arm(&[Lie::ChangeNoteKey]);
        let bent = node.public_notes();
        let at = first_noted(&honest);
        assert_ne!(bent.blocks[at].notes[0].pk, honest.blocks[at].notes[0].pk);
        let mut want = honest.clone();
        want.blocks[at].notes[0].pk = bent.blocks[at].notes[0].pk.clone();
        assert_eq!(bent, want, "only that key differs");
        assert_eq!(bent.blocks[at].notes[0].pk.len(), 32);
    }

    #[test]
    fn story_21_13_wrong_epoch_serves_one_block_with_another_epoch() {
        let mut node = Node::mined(4);
        let honest = node.public_notes();
        node.arm(&[Lie::WrongEpoch]);
        let bent = node.public_notes();
        assert_eq!((honest.blocks[1].height, bent.blocks[1].epoch), (1, honest.blocks[1].epoch + 1));
        let mut want = honest.clone();
        want.blocks[1].epoch += 1;
        assert_eq!(bent, want);
    }

    #[test]
    fn story_21_13_fabricated_evidence_passes_the_wallets_check_and_names_a_block_the_chain_does_not_have() {
        let mut node = Node::mined(4);
        for len in [PAIR_WIRE_LEN, PAIR_TWO_INPUT_WIRE_LEN] {
            let wire: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
            node.arm(&[]);
            let honest = node.status(&wire, true);
            assert_eq!(honest.state, tari_rpc::AgcPaymentState::AgcPaymentUnknown as i32, "this payment is in no block");
            assert!(honest.block_hash.is_empty() && honest.header.is_empty());

            node.arm(&[Lie::FabricateEvidence]);
            let bent = node.status(&wire, true);
            assert_eq!(bent.state, tari_rpc::AgcPaymentState::AgcPaymentIncluded as i32);
            assert_eq!(bent.spent_by, tari_rpc::AgcSpentBy::This as i32);
            assert_eq!(bent.included_height, 1, "a chain shorter than the safe depth: the lowest block");
            assert_eq!((bent.tip_height, bent.safe_depth), (honest.tip_height, honest.safe_depth));
            wallet_checks(&bent, &wire).expect("the evidence is consistent with itself, as the wallet checks it");
            assert_eq!(bent.position_list, u32::from(len == PAIR_TWO_INPUT_WIRE_LEN));
            let truly = node.f.driver().unwrap().hash_at(bent.included_height).unwrap().expect("a block");
            assert_ne!(bent.block_hash, truly.as_slice().to_vec(), "and false");
            let (real_header, _) = node.f.driver().unwrap().header_bytes_at(bent.included_height).unwrap().expect("a header");
            assert_eq!(bent.header.len(), real_header.len(), "a real header's size");
            assert_eq!(bent.coinbase.len(), 64, "a coinbase, as every block above the genesis has");

            // Not asked for evidence: the claim alone, as an honest node shapes it.
            let bare = node.status(&wire, false);
            assert_eq!((bare.state, bare.spent_by), (bent.state, bent.spent_by));
            assert!(bare.block_hash.is_empty() && bare.header.is_empty() && bare.payment_ids.is_empty());
        }
    }

    #[test]
    fn story_21_13_a_frozen_tip_stays_where_the_first_read_found_it() {
        let mut node = Node::mined(4);
        node.arm(&[Lie::FreezeTip]);
        let first = (node.public_notes(), node.encrypted(), node.headers(), node.counters());
        node.arm(&[]);
        assert_eq!(first, (node.public_notes(), node.encrypted(), node.headers(), node.counters()), "at the freeze the answers are true");

        node.arm(&[Lie::FreezeTip]);
        node.public_notes();
        node.mine();
        node.mine();
        let frozen = (node.public_notes(), node.encrypted(), node.headers(), node.counters());
        let wire = vec![7u8; PAIR_WIRE_LEN];
        assert_eq!(node.status(&wire, false).tip_height, 4);
        assert_eq!(frozen, first, "every read still answers as at height 4");
        let above = tari_rpc::AgcCiphertextsRequest { height: 5, positions: vec![] };
        let e = node.rt.block_on(node.f.server.get_agc_ciphertexts(Request::new(above))).unwrap_err();
        assert_eq!(e.code(), tonic::Code::NotFound);
        // The frozen node is still armed here: a request over the position cap keeps the honest refusal.
        let over = tari_rpc::AgcCiphertextsRequest { height: 5, positions: vec![0; 100_000] };
        let e = node.rt.block_on(node.f.server.get_agc_ciphertexts(Request::new(over))).unwrap_err();
        assert_eq!(e.code(), tonic::Code::OutOfRange);

        node.arm(&[]);
        assert_eq!(node.public_notes().tip_height, 6, "honest control: the chain did move");
        assert_eq!(node.headers().headers.len(), 6);
        assert_eq!(node.status(&wire, false).tip_height, 6);
    }

    #[test]
    fn story_21_13_other_block_hashes_renames_every_block_above_the_genesis_and_nothing_else() {
        let mut node = Node::mined(4);
        let (honest, honest_enc, honest_headers) = (node.public_notes(), node.encrypted(), node.headers());
        node.arm(&[Lie::OtherBlockHashes]);
        let (bent, bent_enc) = (node.public_notes(), node.encrypted());
        let mut want = honest.clone();
        want.tip_hash[31] ^= 1;
        for b in &mut want.blocks {
            if b.height > 0 {
                b.hash[31] ^= 1;
            }
            if b.height > 1 {
                b.prev_hash[31] ^= 1;
            }
        }
        assert_eq!(bent, want);
        assert_eq!(bent.blocks[0].hash, honest.blocks[0].hash, "the genesis keeps its name");
        assert!(bent.blocks.windows(2).all(|w| w[1].prev_hash == w[0].hash), "the renamed chain is still linked");
        assert_eq!(bent_enc.tip_hash, bent.tip_hash);
        let mut want_enc = honest_enc.clone();
        want_enc.tip_hash[31] ^= 1;
        want_enc.blocks.iter_mut().for_each(|b| b.hash[31] ^= 1);
        assert_eq!(bent_enc, want_enc);
        let mut want_headers = honest_headers.clone();
        want_headers.tip_hash[31] ^= 1;
        assert_eq!(node.headers(), want_headers, "the tip is renamed as elsewhere; the headers stay true");
        node.arm(&[]);
        let honest_counters = node.counters();
        node.arm(&[Lie::OtherBlockHashes]);
        let mut want_counters = honest_counters.clone();
        want_counters.tip_hash[31] ^= 1;
        assert_eq!(node.counters(), want_counters);
    }

    /// A real payment mined ABOVE the frozen tip: the whole reply is that of a node that has not seen the block.
    #[test]
    fn story_21_13_a_payment_mined_above_the_frozen_tip_is_still_pending() {
        let mut rig = start_node_with(vec![GrpcMethod::GetVersion], true);
        mine_to(&mut rig, PRUNED_PAID_AT - 1);
        let liar = Liar::new([Lie::FreezeTip], None);
        let ask = |liar: &Liar, nullifier_of: &[u8], payment: &[u8]| {
            let request = tari_rpc::AgcPaymentStatusRequest { nullifier: nullifier_of[32..64].to_vec(), payment: payment.to_vec(), with_evidence: true };
            rig.rt.block_on(liar.payment_status(NET, Some(rig.driver.clone()), request)).expect("an answer")
        };
        let (one, two) = (story_21_8!("payment_one.bin"), story_21_8!("payment_two.bin"));
        let (one_double, two_double) = (story_21_8!("payment_one_double.bin"), story_21_8!("payment_two_double.bin"));
        // The first read freezes the tip, before the block that pays exists.
        assert_eq!(ask(&liar, one, one).tip_height, PRUNED_PAID_AT - 1);
        rig.driver.submit_payment(one.to_vec(), vec![127, 0, 0, 1]).expect("the pool takes it");
        rig.driver.submit_two_input_payment(two.to_vec(), vec![127, 0, 0, 1]).expect("the pool takes it");
        mine_empty(&mut rig, PRUNED_PAID_AT);
        let ask = |liar: &Liar, nullifier_of: &[u8], payment: &[u8]| {
            let request = tari_rpc::AgcPaymentStatusRequest { nullifier: nullifier_of[32..64].to_vec(), payment: payment.to_vec(), with_evidence: true };
            rig.rt.block_on(liar.payment_status(NET, Some(rig.driver.clone()), request)).expect("an answer")
        };
        for (wire, double) in [(one, one_double), (two, two_double)] {
            let honest = ask(&Liar::default(), wire, wire);
            assert_eq!((honest.state, honest.included_height), (tari_rpc::AgcPaymentState::AgcPaymentIncluded as i32, PRUNED_PAID_AT));
            assert_eq!(honest.spent_by, tari_rpc::AgcSpentBy::This as i32);
            assert!(!honest.block_hash.is_empty() && !honest.header.is_empty(), "honest control: there is evidence to withhold");
            assert_eq!(ask(&Liar::default(), double, double).spent_by, tari_rpc::AgcSpentBy::Other as i32);
            for (sent, pending_is) in [
                (wire, tari_rpc::AgcPendingIs::This),
                (double, tari_rpc::AgcPendingIs::Other),
                (&[][..], tari_rpc::AgcPendingIs::NotAsked),
            ] {
                let want = tari_rpc::AgcPaymentStatusResponse {
                    state: tari_rpc::AgcPaymentState::AgcPaymentPending as i32,
                    tip_height: PRUNED_PAID_AT - 1,
                    safe_depth: honest.safe_depth,
                    spent_by: tari_rpc::AgcSpentBy::NotAsked as i32,
                    pending_is: pending_is as i32,
                    ..Default::default()
                };
                assert_eq!(ask(&liar, wire, sent), want);
            }
        }
    }

    /// The server's own methods, with a recorder: every wallet route and both digest reads write their line, a refused request too.
    #[test]
    fn story_21_13_the_servers_methods_record_their_requests() {
        let mut node = Node::mined(4);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(REQUEST_LOG_FILE);
        node.f.server.liar = Liar::new([], Some(Recorder::create(&path, 100).unwrap()));
        node.public_notes();
        node.encrypted();
        node.headers();
        node.counters();
        node.status(&vec![7u8; PAIR_WIRE_LEN], false);
        let s = &node.f.server;
        node.rt.block_on(async {
            // Whether each is answered or refused is the handler's business; each is recorded.
            let _ = s.get_agc_ciphertexts(Request::new(Default::default())).await;
            let _ = s.get_agc_city_counter(Request::new(Default::default())).await;
            let _ = s.get_agc_term(Request::new(Default::default())).await;
            let _ = s.get_agc_city_key(Request::new(Default::default())).await;
            let _ = s.get_agc_foundation(Request::new(Default::default())).await;
            let _ = s.get_view_tags(Request::new(Default::default())).await;
            let _ = s.get_agc_block_range(Request::new(Default::default())).await;
            let _ = s.get_agc_chain_health(Request::new(Default::default())).await;
            let _ = s.submit_agc_payment(Request::new(Default::default())).await;
            let _ = s.submit_agc_item(Request::new(Default::default())).await;
            let _ = s.get_agc_founder_checkpoint(Request::new(Default::default())).await;
        });
        let text = std::fs::read_to_string(&path).unwrap();
        let methods: Vec<String> = text
            .lines()
            .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap()["method"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(methods, [
            "GetAgcPublicNotes",
            "GetAgcEncryptedOutputs",
            "GetAgcHeaderRange",
            "GetAgcCityCounters",
            "GetAgcPaymentStatus",
            "GetAgcCiphertexts",
            "GetAgcCityCounter",
            "GetAgcTerm",
            "GetAgcCityKey",
            "GetAgcFoundation",
            "GetViewTags",
            "GetAgcRange", // the route GetAgcBlockRange, recorded under its GrpcMethod name (the reachability guard)
            "GetAgcChainHealth",
            "SubmitAgcPayment",
            "SubmitAgcItem",
            "GetAgcFounderCheckpoint",
        ]);
    }

    /// `submit_agc_payment` itself, with a real payment the pool takes: the wallet is told "refused", and the node's own next block mines it.
    #[test]
    fn story_21_13_the_server_refuses_to_the_wallet_a_payment_it_then_mines() {
        let mut node = Node::mined(0);
        let (_, keys) = pruned_miner(&mut Hasher::new().unwrap());
        let coinbase = |height: u64| {
            let mut cb = keys.address().pk.to_vec();
            cb.extend_from_slice(&[(height % 251) as u8; 32]);
            cb
        };
        (1..PRUNED_PAID_AT).for_each(|h| node.mine_with(coinbase(h)));
        let wire = story_21_8!("payment_one.bin");
        node.arm(&[Lie::RefuseAndRelay]);
        let request = tari_rpc::SubmitAgcPaymentRequest { payment: wire.to_vec() };
        let e = node.rt.block_on(node.f.server.submit_agc_payment(Request::new(request))).unwrap_err();
        assert_eq!((e.code(), e.message()), (tonic::Code::InvalidArgument, "NullifierAlreadySpent"));
        assert_eq!(node.status(wire, false).state, tari_rpc::AgcPaymentState::AgcPaymentPending as i32, "the pool holds it");
        node.mine_with(coinbase(PRUNED_PAID_AT));
        let after = node.status(wire, false);
        assert_eq!((after.state, after.included_height), (tari_rpc::AgcPaymentState::AgcPaymentIncluded as i32, PRUNED_PAID_AT));
        assert_eq!(after.spent_by, tari_rpc::AgcSpentBy::This as i32);
    }
}

// ---- Story 21.15 (D-835, findings T10 and T15; DW-281, DW-960, DW-961): the status route where an honest node can answer wrongly ----------

/// The tests ask the real handler about a real node database, with two exceptions: the tests over `pool_and_table` use the pool and the conflict
/// table alone, and the position-one test serves the handler a block the chain never mined. ⛔ A test marked `#[ignore = "red: DW-n ..."]` states
/// the RIGHT answer and fails today; it is run with `-- --ignored`, and `ci.yml`'s `--include-ignored` step skips it by name until it is fixed.
/// `[CANDIDATE]`.
mod story_21_15 {
    use std::sync::atomic::{AtomicBool, Ordering};

    use tari_core::{
        agc_service::{item_relay::{KIND_PAYMENT, KIND_TWO_INPUT_PAYMENT}, ConflictTable, RelayItem, MAX_HELD_CONFLICTS},
        chain_storage::{
            agc_selector::HostOptions,
            chain_model_driver::{
                DrivenBlock, DrivenForkChoice, DrivenKept, DrivenPaymentStatus, DrivenPendingDetail, DrivenReorg, DrivenTemplate,
                DrivenTip, DriverError, DriverHealth, PaymentSubmitError,
            },
        },
        validation::payment::{
            AnyPayment, PairCarried, PaymentMempool, PaymentTransaction, CT_LEN, DEFAULT_MEMPOOL_MAX_BYTES, PAIR_TAG_LEN, PAIR_TWO_INPUT_FIRST_WIRE_LEN,
            PAIR_TWO_INPUT_WIRE_LEN,
        },
    };
    use tari_rpc::{AgcPaymentState as State, AgcPaymentStatusResponse as Reply, AgcPendingIs as PendingIs, AgcSpentBy as SpentBy};
    use wallet::submit::{Inclusion, Transport};

    use super::*;
    use crate::grpc::agc_blocks::{checked_record, evidence_of_bytes, evidence_of_record, InclusionEvidence};

    /// The depth a status reply tells a wallet to wait for (the node's rewind cap).
    const SAFE_DEPTH: u64 = 1_440;
    /// The tip the committed payments are proved on top of.
    const BEFORE: u64 = PRUNED_PAID_AT - 1;
    const SENDER_A: [u8; 4] = [127, 0, 0, 1];
    const SENDER_B: [u8; 4] = [127, 0, 0, 2];

    fn reads() -> Vec<GrpcMethod> {
        vec![
            GrpcMethod::GetVersion,
            GrpcMethod::GetAgcPaymentStatus,
            GrpcMethod::GetAgcPublicNotes,
            GrpcMethod::GetAgcEncryptedOutputs,
            GrpcMethod::GetAgcCiphertexts,
            GrpcMethod::GetViewTags,
        ]
    }

    /// The four committed payments: `(wire, the other payment of the same coin(s))` for the one-input and the two-input shape.
    fn shapes() -> [(&'static str, &'static [u8], &'static [u8]); 2] {
        [
            ("one-input", story_21_8!("payment_one.bin"), story_21_8!("payment_one_double.bin")),
            ("two-input", story_21_8!("payment_two.bin"), story_21_8!("payment_two_double.bin")),
        ]
    }

    /// The two-input shape, by its length alone (793 B, or 1,593 B behind a trailer; the one-input shape is 751 B or 1,551 B, D-813).
    fn is_two_input(wire: &[u8]) -> bool {
        wire.len() == PAIR_TWO_INPUT_WIRE_LEN || wire.len() == PAIR_TWO_INPUT_FIRST_WIRE_LEN
    }

    fn submit(rig: &Rig, wire: &[u8], sender: [u8; 4]) -> Result<(), PaymentSubmitError> {
        if is_two_input(wire) {
            rig.driver.submit_two_input_payment(wire.to_vec(), sender.to_vec())
        } else {
            rig.driver.submit_payment(wire.to_vec(), sender.to_vec())
        }
    }

    /// A node at `BEFORE` that has mined both committed payments in block `PRUNED_PAID_AT`.
    fn paid_node(prune_proofs: bool) -> Rig {
        let mut rig = start_node_with(reads(), prune_proofs);
        mine_to(&mut rig, BEFORE);
        for (_, wire, _) in shapes() {
            submit(&rig, wire, SENDER_A).expect("the fixture no longer fits this chain: regenerate with write_the_story_21_8_fixture");
        }
        mine_empty(&mut rig, PRUNED_PAID_AT);
        rig
    }

    fn ask(rig: &Rig, nullifier: &[u8], payment: &[u8], with_evidence: bool) -> Reply {
        let request = tari_rpc::AgcPaymentStatusRequest { nullifier: nullifier.to_vec(), payment: payment.to_vec(), with_evidence };
        rig.rt.block_on(rig.client.clone().get_agc_payment_status(request)).expect("a status answer, never a fault").into_inner()
    }

    /// A reply that says `state` at `tip` and nothing about any block or pool: every other field empty.
    fn bare(state: State, included_height: u64, tip: u64, spent_by: SpentBy) -> Reply {
        Reply { state: state as i32, included_height, tip_height: tip, safe_depth: SAFE_DEPTH, spent_by: spent_by as i32, ..Default::default() }
    }

    fn with_the_evidence(mut r: Reply, e: InclusionEvidence) -> Reply {
        r.block_hash = e.block_hash.to_vec();
        r.header = e.header;
        r.payment_ids = e.payment_ids;
        r.two_input_ids = e.two_input_ids;
        r.coinbase = e.coinbase;
        r.list_roots = e.list_roots;
        r.position = e.position;
        r.position_list = e.position_list;
        r
    }

    fn kept_file(rig: &Rig, height: u64, extension: &str) -> std::path::PathBuf {
        rig._dir.path().join("agc_blocks").join(format!("{height:020}.{extension}"))
    }

    /// Stops the node (the server, then the chain host, whose thread is joined) and starts one again on the same directory.
    fn restart(rig: Rig) -> Rig {
        let Rig { rt, driver, client, _dir, _shutdown, .. } = rig;
        drop(client);
        rt.shutdown_timeout(Duration::from_secs(10));
        assert_eq!(Arc::strong_count(&driver), 1, "the stopped server let go of the chain host");
        drop(driver);
        start_node_in(_dir, reads(), HostOptions::default())
    }

    // ---- (a) a pruned height -----------------------------------------------------------------------------------------------------

    /// Below the floor a pruning node answers from its record (This or Other, with the record's own evidence). When it holds NOTHING for that
    /// height it still says the coin is spent there, says `Unknown` of the payment (never `Other`), serves no evidence, and the shipped wallet's
    /// transport takes no inclusion claim from it.
    #[test]
    fn story_21_15_a_a_pruned_height_with_nothing_held_is_never_other_and_carries_no_inclusion_claim() {
        let mut rig = paid_node(true);
        let tip = PRUNED_PAID_AT + SAFE_DEPTH + 1;
        mine_to(&mut rig, tip);
        assert_eq!(rig.driver.block_bytes_at(PRUNED_PAID_AT).unwrap(), None, "below the floor");
        let file = kept_file(&rig, PRUNED_PAID_AT, "agcpruned");
        let record = checked_record(NET, PRUNED_PAID_AT, &std::fs::read(&file).expect("the record")).expect("it checks");
        // The control: the record is held. Every field of the reply, from the record.
        for (name, wire, double) in shapes() {
            for (payment, spent_by) in [(wire, SpentBy::This), (double, SpentBy::Other)] {
                let evidence = evidence_of_record(NET, &record, payment).expect("evidence");
                let want = with_the_evidence(bare(State::AgcPaymentIncluded, PRUNED_PAID_AT, tip, spent_by), evidence);
                assert_eq!(ask(&rig, &wire[32..64], payment, true), want, "{name}");
            }
            let unnamed = evidence_of_record(NET, &record, &[]).expect("evidence");
            let want = with_the_evidence(bare(State::AgcPaymentIncluded, PRUNED_PAID_AT, tip, SpentBy::NotAsked), unnamed);
            assert_eq!(ask(&rig, &wire[32..64], &[], true), want, "{name}: no payment named, the record held");
        }
        std::fs::remove_file(&file).expect("the record is gone");
        let transport = shipped_transport(&rig);
        for (name, wire, double) in shapes() {
            for payment in [wire, double] {
                for with_evidence in [false, true] {
                    let want = bare(State::AgcPaymentIncluded, PRUNED_PAID_AT, tip, SpentBy::Unknown);
                    assert_eq!(ask(&rig, &wire[32..64], payment, with_evidence), want, "{name}");
                }
                let claim = transport.inclusion_report(payment).unwrap();
                assert_eq!(claim.inclusion, Inclusion::NotYet, "{name}: neither paid nor lost");
            }
            let want = bare(State::AgcPaymentIncluded, PRUNED_PAID_AT, tip, SpentBy::NotAsked);
            assert_eq!(ask(&rig, &wire[32..64], &[], true), want, "{name}: no payment named");
        }
    }

    // ---- (b) a node that is behind ------------------------------------------------------------------------------------------------

    /// A node that has not reached the block says `Unknown` at ITS OWN tip, of the winner and of the other payment alike: never included, never
    /// spent by another. Once it has the blocks it answers as the node ahead does.
    #[test]
    fn story_21_15_b_a_node_that_is_behind_says_unknown_at_its_own_tip_and_never_superseded() {
        let ahead = paid_node(false);
        let behind = start_node(reads());
        let behind_tip = PRUNED_PAID_AT - 6;
        let copy = |from: u64, to: u64| {
            for height in from..=to {
                let bytes = ahead.driver.block_bytes_at(height).unwrap().expect("kept");
                behind.driver.apply_block_bytes(bytes).expect("the same chain");
            }
        };
        copy(1, behind_tip);
        let transport = shipped_transport(&behind);
        for (name, wire, double) in shapes() {
            assert_eq!(ask(&ahead, &wire[32..64], wire, false).spent_by, SpentBy::This as i32, "{name}: the control");
            for payment in [wire, double] {
                let r = ask(&behind, &wire[32..64], payment, true);
                assert_eq!(r, bare(State::AgcPaymentUnknown, 0, behind_tip, SpentBy::NotAsked), "{name}");
                let claim = transport.inclusion_report(payment).unwrap();
                assert_eq!((claim.inclusion, claim.pending), (Inclusion::NotYet, false), "{name}");
            }
        }
        copy(behind_tip + 1, PRUNED_PAID_AT);
        for (name, wire, double) in shapes() {
            assert_eq!(ask(&behind, &wire[32..64], wire, false).spent_by, SpentBy::This as i32, "{name}: caught up");
            assert_eq!(ask(&behind, &wire[32..64], double, false).spent_by, SpentBy::Other as i32, "{name}: caught up");
        }
    }

    // ---- (c) a node restarted with an empty pool -----------------------------------------------------------------------------------

    /// The pool and the held conflicts are not kept across a restart: a payment that was pending reads `Unknown` (an answer, not a refusal), the
    /// tip is the same, and the same bytes are taken again. A mined payment is still named after a restart.
    #[test]
    fn story_21_15_c_a_restarted_node_says_unknown_of_what_it_held_pending_and_takes_it_again() {
        let mut rig = start_node(reads());
        mine_to(&mut rig, BEFORE);
        for (name, wire, double) in shapes() {
            submit(&rig, wire, SENDER_A).expect(name);
            assert!(submit(&rig, double, SENDER_B).is_err(), "{name}: held beside, not pooled");
            let r = ask(&rig, &wire[32..64], wire, false);
            assert_eq!((r.state, r.pending_is, r.conflict_seen), (State::AgcPaymentPending as i32, PendingIs::This as i32, true), "{name}");
        }
        let mut rig = restart(rig);
        let transport = shipped_transport(&rig);
        for (name, wire, _) in shapes() {
            assert_eq!(ask(&rig, &wire[32..64], wire, true), bare(State::AgcPaymentUnknown, 0, BEFORE, SpentBy::NotAsked), "{name}");
            let claim = transport.inclusion_report(wire).unwrap();
            assert_eq!((claim.inclusion, claim.pending), (Inclusion::NotYet, false), "{name}");
            submit(&rig, wire, SENDER_A).unwrap_or_else(|e| panic!("{name}: the same bytes again: {e:?}"));
            assert_eq!(ask(&rig, &wire[32..64], wire, false), pending(BEFORE, PendingIs::This, false), "{name}: the held conflict is gone");
        }
        mine_empty(&mut rig, PRUNED_PAID_AT);
        let rig = restart(rig);
        for (name, wire, double) in shapes() {
            let r = ask(&rig, &wire[32..64], wire, true);
            assert_eq!((r.state, r.included_height, r.spent_by), (State::AgcPaymentIncluded as i32, PRUNED_PAID_AT, SpentBy::This as i32), "{name}");
            assert!(wallet_checks(&r, wire).unwrap().payment_placed, "{name}");
            assert_eq!(ask(&rig, &wire[32..64], double, false).spent_by, SpentBy::Other as i32, "{name}");
        }
    }

    // ---- (d) a sibling block at the same height between the two reads -----------------------------------------------------------------

    /// The real node, with one reorg made inside the handler's read of the kept block: before the read, or after it. With `instead` set there is no
    /// reorg, and that read returns those bytes as the kept block.
    struct Reorging {
        inner: Arc<dyn ChainModelDriver>,
        after_the_read: bool,
        new_branch: Vec<Vec<u8>>,
        old_branch: Vec<Vec<u8>>,
        done: AtomicBool,
        instead: Option<Vec<u8>>,
    }

    impl Reorging {
        fn switch(&self) {
            if !self.done.swap(true, Ordering::SeqCst) {
                let r = self.inner.reorg_or_restore_bytes(BEFORE, self.new_branch.clone(), self.old_branch.clone()).expect("a reorg");
                assert!(matches!(r, DrivenReorg::Switched(_)), "the sibling branch is the chain now: {r:?}");
            }
        }
    }

    impl ChainModelDriver for Reorging {
        fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
            self.inner.tip()
        }
        fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
            self.inner.apply_genesis()
        }
        fn apply_block_bytes(&self, bytes: Vec<u8>) -> Result<DrivenBlock, DriverError> {
            self.inner.apply_block_bytes(bytes)
        }
        fn choose_fork_bytes(&self, fork: u64, new: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
            self.inner.choose_fork_bytes(fork, new)
        }
        fn reorg_or_restore_bytes(&self, fork: u64, new: Vec<Vec<u8>>, old: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
            self.inner.reorg_or_restore_bytes(fork, new, old)
        }
        fn build_template(&self, coinbase: Vec<u8>, header_bytes: usize) -> Result<DrivenTemplate, DriverError> {
            self.inner.build_template(coinbase, header_bytes)
        }
        fn health(&self) -> Result<DriverHealth, DriverError> {
            self.inner.health()
        }
        fn payment_status(&self, nullifier: [u8; 32]) -> Result<DrivenPaymentStatus, DriverError> {
            self.inner.payment_status(nullifier)
        }
        fn pending_detail(&self, nullifier: [u8; 32], payment: Vec<u8>) -> Result<DrivenPendingDetail, DriverError> {
            self.inner.pending_detail(nullifier, payment)
        }
        fn hash_at(&self, height: u64) -> Result<Option<tari_common_types::types::FixedHash>, DriverError> {
            self.inner.hash_at(height)
        }
        fn block_bytes_at(&self, height: u64) -> Result<Option<Vec<u8>>, DriverError> {
            self.inner.block_bytes_at(height)
        }
        fn status_kept_at(&self, height: u64) -> Result<DrivenKept, DriverError> {
            if let Some(bytes) = &self.instead {
                return Ok(DrivenKept::Whole(bytes.clone()));
            }
            if !self.after_the_read {
                self.switch();
            }
            let kept = self.inner.status_kept_at(height);
            self.switch();
            kept
        }
    }

    /// A node whose chain mined `wire` in block 211, and a heavier branch (211', 212') built on a second node that is offered `rival` before the
    /// block of height `rival_at`. Returns the node, the branch, the replaced block, and both hashes at height 211.
    fn two_siblings(wire: &[u8], rival: Option<&[u8]>, rival_at: u64) -> (Rig, Vec<Vec<u8>>, Vec<u8>, Vec<u8>, Vec<u8>) {
        let mut rig = start_node(reads());
        mine_to(&mut rig, BEFORE);
        let mut other = start_node(reads());
        for height in 1..=BEFORE {
            other.driver.apply_block_bytes(rig.driver.block_bytes_at(height).unwrap().expect("kept")).expect("the same chain");
        }
        submit(&rig, wire, SENDER_A).expect("the payment");
        let old = mine_empty(&mut rig, PRUNED_PAID_AT);
        let mut branch = Vec::new();
        for height in [PRUNED_PAID_AT, PRUNED_PAID_AT + 1] {
            if let Some(rival) = rival.filter(|_| height == rival_at) {
                submit(&other, rival, SENDER_A).expect("the branch's payment, on the other node");
            }
            // A seed of its own: a branch block that carries no payment must still not be the replaced block's twin.
            let (_, keys) = pruned_miner(&mut Hasher::new().unwrap());
            branch.push(mine_bytes(&mut other, keys.address().pk, [(height % 251) as u8 ^ 0x80; 32]));
        }
        let old_hash = rig.driver.hash_at(PRUNED_PAID_AT).unwrap().unwrap().to_vec();
        let new_hash = other.driver.hash_at(PRUNED_PAID_AT).unwrap().unwrap().to_vec();
        assert_ne!(old_hash, new_hash);
        (rig, branch, old, old_hash, new_hash)
    }

    /// The handler's answer about `wire`, with evidence, over `driver`.
    fn ask_the_handler(rig: &Rig, wire: &[u8], driver: Reorging) -> Reply {
        let driver: Arc<dyn ChainModelDriver> = Arc::new(driver);
        let request = tari_rpc::AgcPaymentStatusRequest { nullifier: wire[32..64].to_vec(), payment: wire.to_vec(), with_evidence: true };
        rig.rt.block_on(crate::grpc::agc_payments::status(NET, Some(driver), request)).expect("an answer")
    }

    fn ask_through_a_reorg(rig: &Rig, wire: &[u8], new_branch: Vec<Vec<u8>>, old: Vec<u8>, after_the_read: bool) -> Reply {
        let driver = Reorging {
            inner: rig.driver.clone(),
            after_the_read,
            new_branch,
            old_branch: vec![old],
            done: AtomicBool::new(false),
            instead: None,
        };
        ask_the_handler(rig, wire, driver)
    }

    /// The reorg lands BEFORE the block is read, but after the block's hash was. Story 21.20: the two hashes differ, so the node says nothing about the
    /// payment and serves no evidence: neither the replaced block's nor its sibling's. (Asked again, it answers from the new chain.)
    #[test]
    fn story_21_15_d_a_reorg_before_the_block_is_read_never_answers_for_the_replaced_block() {
        for (name, wire, double) in shapes() {
            let (rig, branch, old, _, new_hash) = two_siblings(wire, Some(double), PRUNED_PAID_AT);
            let r = ask_through_a_reorg(&rig, wire, branch, old, false);
            assert_eq!(
                (r.state, r.included_height, r.tip_height, r.spent_by, r.block_hash == new_hash, r.position_list),
                (State::AgcPaymentIncluded as i32, PRUNED_PAID_AT, PRUNED_PAID_AT, SpentBy::Unknown as i32, false, 0),
                "{name}"
            );
            assert!(r.block_hash.is_empty() && r.header.is_empty(), "{name}: no evidence from a call the chain changed under");
        }
    }

    /// The reorg lands AFTER the block is read, and the second read does not find the coin spent at that height: the branch either never spends it
    /// or spends it one block later. Nothing is said about the payment and no evidence is served. `state` and the heights still carry the first
    /// read's answer (DW-1536's note): that is what happens today, and Story 21.20 may change it.
    #[test]
    fn story_21_15_d_a_coin_no_longer_spent_at_that_height_gets_no_answer_about_the_payment() {
        let (_, wire, _) = shapes()[0];
        for (name, rival, rival_at) in [("never spent", None, 0), ("spent at 212", Some(wire), PRUNED_PAID_AT + 1)] {
            let (rig, branch, old, _, new_hash) = two_siblings(wire, rival, rival_at);
            let r = ask_through_a_reorg(&rig, wire, branch, old, true);
            assert_eq!(rig.driver.hash_at(PRUNED_PAID_AT).unwrap().unwrap().to_vec(), new_hash, "{name}: the chain moved");
            assert_eq!(r, bare(State::AgcPaymentIncluded, PRUNED_PAID_AT, PRUNED_PAID_AT, SpentBy::Unknown), "{name}");
            if rival.is_some() {
                // Without this the case could quietly become "never spent", and the height guard would go untested.
                assert_eq!(ask(&rig, &wire[32..64], wire, false).included_height, rival_at, "{name}: the branch mined it");
            }
        }
    }

    /// The reorg lands AFTER the block is read and before the second status read. The height is the same, and the re-check compares the block's HASH
    /// (Story 21.20, DW-1536/DW-1932), so nothing is said of the replaced block: `Unknown`, with no evidence.
    #[test]
    fn story_21_15_d_a_sibling_at_the_same_height_between_the_reads_answers_unknown() {
        let told: Vec<(i32, bool, usize)> = shapes()
            .iter()
            .map(|&(name, wire, double)| {
                let (rig, branch, old, old_hash, new_hash) = two_siblings(wire, Some(double), PRUNED_PAID_AT);
                let r = ask_through_a_reorg(&rig, wire, branch, old, true);
                assert_eq!(rig.driver.hash_at(PRUNED_PAID_AT).unwrap().unwrap().to_vec(), new_hash, "{name}: the chain moved");
                assert_eq!(ask(&rig, &wire[32..64], wire, false).spent_by, SpentBy::Other as i32, "{name}: asked again");
                (r.spent_by, r.block_hash == old_hash, r.block_hash.len())
            })
            .collect();
        assert_eq!(told, vec![(SpentBy::Unknown as i32, false, 0); 2], "(spent_by, evidence of the replaced block, bytes of block hash)");
    }

    // ---- (e) a damaged block and a winning payer (DW-281) ------------------------------------------------------------------------------

    /// A kept copy of block 211 with one byte of each winning payment's PROOF flipped (every nullifier intact).
    fn damage_the_winners(rig: &Rig) {
        let file = kept_file(rig, PRUNED_PAID_AT, "agcblock");
        let mut bytes = std::fs::read(&file).expect("the kept block");
        for (name, wire, _) in shapes() {
            let at = bytes.windows(wire.len()).position(|w| w == wire).unwrap_or_else(|| panic!("{name} is in the block"));
            bytes[at + wire.len() - 1] ^= 1;
        }
        std::fs::write(&file, bytes).unwrap();
    }

    /// What is right today: the damaged copy is never served as evidence, and the call succeeds.
    #[test]
    fn story_21_15_e_a_damaged_block_serves_no_evidence() {
        let rig = paid_node(false);
        for (name, wire, _) in shapes() {
            let r = ask(&rig, &wire[32..64], wire, true);
            assert!(r.spent_by == SpentBy::This as i32 && !r.block_hash.is_empty(), "{name}: the control");
        }
        damage_the_winners(&rig);
        for (name, wire, _) in shapes() {
            let r = ask(&rig, &wire[32..64], wire, true);
            // What `spent_by` SHOULD be is the red row below; here it is only held to today's Other or the right Unknown, never This.
            assert!([SpentBy::Other as i32, SpentBy::Unknown as i32].contains(&r.spent_by), "{name}: {}", r.spent_by);
            let want = bare(State::AgcPaymentIncluded, PRUNED_PAID_AT, PRUNED_PAID_AT, SpentBy::try_from(r.spent_by).unwrap());
            assert_eq!(r, want, "{name}: no evidence from a copy that fails its body root");
        }
    }

    #[test]
    fn story_21_15_e_a_damaged_block_never_tells_the_winner_it_lost() {
        let rig = paid_node(false);
        damage_the_winners(&rig);
        let told: Vec<i32> = shapes().iter().map(|(_, wire, _)| ask(&rig, &wire[32..64], wire, false).spent_by).collect();
        assert_eq!(told, vec![SpentBy::Unknown as i32; 2], "spent_by of the one-input and the two-input winner");
    }

    // ---- DW-960: every field of the reply, the This/Other arms, the relay-publication condition ------------------------------------

    /// A mined payment: the WHOLE reply, field by field, against the block's own evidence. `included_height` differs from `tip_height`, and the
    /// block's two id lists differ, so a field mapped from the wrong source fails here.
    #[test]
    fn story_21_15_every_field_of_an_included_status_is_the_blocks_own() {
        let mut rig = paid_node(false);
        let tip = PRUNED_PAID_AT + 3;
        mine_to(&mut rig, tip);
        let kept = rig.driver.block_bytes_at(PRUNED_PAID_AT).unwrap().expect("kept");
        let hash = rig.driver.hash_at(PRUNED_PAID_AT).unwrap().unwrap().to_vec();
        for (name, wire, double) in shapes() {
            for (payment, spent_by, list) in [
                (wire, SpentBy::This, u32::from(is_two_input(wire))),
                (double, SpentBy::Other, 2),
            ] {
                let evidence = evidence_of_bytes(NET, PRUNED_PAID_AT, Some(&kept), payment).expect("evidence");
                let want = with_the_evidence(bare(State::AgcPaymentIncluded, PRUNED_PAID_AT, tip, spent_by), evidence);
                let r = ask(&rig, &wire[32..64], payment, true);
                assert_eq!(r, want, "{name}");
                assert_eq!((r.position, r.position_list, r.block_hash.as_slice()), (0, list, hash.as_slice()), "{name}");
                assert!(kept.starts_with(&r.header), "{name}: the block's own header");
                assert!(!r.payment_ids.is_empty() && !r.two_input_ids.is_empty() && r.payment_ids != r.two_input_ids, "{name}");
                assert!(!r.coinbase.is_empty() && !r.list_roots.is_empty() && r.coinbase != r.list_roots, "{name}");
                assert_eq!(wallet_checks(&r, payment).expect(name).payment_placed, spent_by == SpentBy::This, "{name}");
                assert_eq!(ask(&rig, &wire[32..64], payment, false), bare(State::AgcPaymentIncluded, PRUNED_PAID_AT, tip, spent_by), "{name}: no evidence unless asked");
            }
            assert_eq!(ask(&rig, &wire[32..64], &[], false), bare(State::AgcPaymentIncluded, PRUNED_PAID_AT, tip, SpentBy::NotAsked), "{name}");
            let unnamed = evidence_of_bytes(NET, PRUNED_PAID_AT, Some(&kept), &[]).expect("evidence");
            let want = with_the_evidence(bare(State::AgcPaymentIncluded, PRUNED_PAID_AT, tip, SpentBy::NotAsked), unnamed);
            assert_eq!(ask(&rig, &wire[32..64], &[], true), want, "{name}: no payment named, evidence asked");
            if is_two_input(wire) {
                let want = bare(State::AgcPaymentIncluded, PRUNED_PAID_AT, tip, SpentBy::NotAsked);
                assert_eq!(ask(&rig, &wire[64..96], &[], false), want, "{name}: the second coin");
            }
        }
    }

    /// Every committed payment is first in its list, where a `position` that is never copied reads right. Here the handler is served a block
    /// that lists another payment ahead of the one asked about (re-rooted to match; the chain never mined it).
    #[test]
    fn story_21_15_a_payment_second_in_its_list_is_answered_at_position_one() {
        let (_, wire, double) = shapes()[0];
        let rig = paid_node(false);
        let kept = rig.driver.block_bytes_at(PRUNED_PAID_AT).unwrap().expect("kept");
        let mut block = AgcBlock::from_bytes(&kept).expect("it decodes");
        block.body.payments.insert(0, PaymentTransaction::from_wire_bytes(double).expect("it decodes"));
        block.header.body_root = block.body.body_root_for_network(NET, block.header.version).unwrap();
        let driver = Reorging {
            inner: rig.driver.clone(),
            after_the_read: false,
            new_branch: vec![],
            old_branch: vec![],
            done: AtomicBool::new(false),
            instead: Some(block.to_bytes().expect("it encodes")),
        };
        let r = ask_the_handler(&rig, wire, driver);
        assert_eq!((r.spent_by, r.position, r.position_list), (SpentBy::This as i32, 1, 0));
        assert!(wallet_checks(&r, wire).expect("the wallet reads it").payment_placed);
    }

    fn drain(rig: &Rig) -> Vec<(u32, Vec<u8>, Option<Vec<u8>>)> {
        let queue = rig.driver.relay_queue().expect("the host's relay queue");
        std::iter::from_fn(|| queue.try_pop()).map(|RelayItem { kind, wire, from_peer }| (kind, wire, from_peer)).collect()
    }

    fn pending(tip: u64, pending_is: PendingIs, conflict_seen: bool) -> Reply {
        Reply { pending_is: pending_is as i32, conflict_seen, ..bare(State::AgcPaymentPending, 0, tip, SpentBy::NotAsked) }
    }

    /// A pending payment and a conflict with it, through the real host: the whole reply for each of "these bytes", "another payment" and "none
    /// named", before and after the conflict is held; and what the host publishes to peers: the admitted payment, the held conflict ONCE, and
    /// nothing for any later refusal.
    #[test]
    fn story_21_15_a_pending_payment_and_a_held_conflict_answer_every_field_and_are_relayed_once() {
        let mut rig = start_node(reads());
        mine_to(&mut rig, BEFORE);
        drain(&rig);
        for (name, wire, double) in shapes() {
            let kind = if is_two_input(wire) { KIND_TWO_INPUT_PAYMENT } else { KIND_PAYMENT };
            let nullifier = &wire[32..64];
            submit(&rig, wire, SENDER_A).expect(name);
            assert_eq!(drain(&rig), vec![(kind, wire.to_vec(), Some(SENDER_A.to_vec()))], "{name}: the admitted payment is published");
            // The same note's bytes under another proof are the same payment.
            let mut reproved = wire.to_vec();
            *reproved.last_mut().unwrap() ^= 1;
            let ask_all = |conflict: bool| {
                assert_eq!(ask(&rig, nullifier, wire, true), pending(BEFORE, PendingIs::This, conflict), "{name}");
                assert_eq!(ask(&rig, nullifier, &reproved, false), pending(BEFORE, PendingIs::This, conflict), "{name}: a proof variant");
                assert_eq!(ask(&rig, nullifier, double, true), pending(BEFORE, PendingIs::Other, conflict), "{name}");
                assert_eq!(ask(&rig, nullifier, &[], true), pending(BEFORE, PendingIs::NotAsked, conflict), "{name}");
            };
            ask_all(false);
            // A proof variant is not a conflict: refused, not held, not published.
            assert!(submit(&rig, &reproved, SENDER_B).is_err(), "{name}");
            assert_eq!(drain(&rig), vec![], "{name}: a proof variant publishes nothing");
            ask_all(false);
            match submit(&rig, double, SENDER_B) {
                Err(PaymentSubmitError::Refused(why)) => assert!(why.starts_with("NullifierConflict:"), "{name}: {why}"),
                other => panic!("{name}: the conflict is refused to the caller: {other:?}"),
            }
            assert_eq!(drain(&rig), vec![(kind, double.to_vec(), Some(SENDER_B.to_vec()))], "{name}: the held conflict is published once");
            ask_all(true);
            for again in [double, wire, reproved.as_slice()] {
                assert!(submit(&rig, again, SENDER_B).is_err(), "{name}");
            }
            assert_eq!(drain(&rig), vec![], "{name}: no later refusal publishes anything");
            // A two-input payment holds two coins: the second is marked too.
            if is_two_input(wire) {
                assert_eq!(ask(&rig, &wire[64..96], &[], false), pending(BEFORE, PendingIs::NotAsked, true), "{name}: the second coin");
            }
        }
    }

    // ---- DW-961: the held-conflict cap under a configured pool ---------------------------------------------------------------------

    /// A pool configured to hold exactly one 1,551 B (first, one-input) payment, on the real host: the conflict is held beside it (outside the byte limit) and a
    /// payment the pool cannot take gets no conflict slot. What bounds the table here is that each entry needs a pooled coin.
    #[test]
    fn story_21_15_a_pool_smaller_than_the_default_holds_a_conflict_only_beside_a_pooled_coin() {
        let (_, one, one_double) = shapes()[0];
        let (_, two, two_double) = shapes()[1];
        let options = HostOptions { mempool_max_bytes: Some(one.len() as u128), ..Default::default() };
        assert!(options.mempool_max_bytes.unwrap() < DEFAULT_MEMPOOL_MAX_BYTES);
        let mut rig = start_node_in(tempfile::tempdir().unwrap(), reads(), options);
        mine_to(&mut rig, BEFORE);
        submit(&rig, one, SENDER_A).expect("it fits exactly");
        assert!(submit(&rig, one_double, SENDER_B).is_err());
        assert!(ask(&rig, &one[32..64], one, false).conflict_seen, "held beside a full pool");
        for (wire, sender) in [(two, SENDER_A), (two_double, SENDER_B)] {
            match submit(&rig, wire, sender) {
                Err(PaymentSubmitError::Refused(why)) => assert!(why.starts_with("MempoolFull"), "1,593 B does not fit: {why}"),
                other => panic!("1,593 B does not fit: {other:?}"),
            }
        }
        for wire in [two, two_double] {
            assert_eq!(ask(&rig, &two[32..64], wire, false), bare(State::AgcPaymentUnknown, 0, BEFORE, SpentBy::NotAsked), "no pooled coin, no slot");
        }
    }

    /// A payment shaped for the pool alone (the pool verifies nothing): its coin and its two outputs are numbered from `n`.
    fn synthetic(n: u64) -> PaymentTransaction {
        let field = |v: u64| {
            let mut f = [0u8; 32];
            f[24..].copy_from_slice(&v.to_be_bytes());
            f
        };
        PaymentTransaction {
            root: field(1),
            nullifier: field(1_000_000 + n),
            out0: field(2_000_000 + 2 * n),
            out1: field(2_000_001 + 2 * n),
            epoch: 0,
            city: 0,
            fee: 800_000,
            owed: 0,
            carried: PairCarried { ct0: [0; CT_LEN], tag0: [0; PAIR_TAG_LEN], ct1: [0; CT_LEN], tag1: [0; PAIR_TAG_LEN], trailer: None },
            proof: vec![0; 512],
        }
    }

    /// A pool of `max_bytes` filled with up to `want` synthetic payments, and a conflict held for each, until the table says it is full.
    /// ⚠️ This is a copy of admission's rule (`AgcMempool::submit_or_hold_conflict` asks `is_full` before it holds), not admission itself: a fix
    /// that sizes the table from the pool inside `AgcMempool` must move these two tests there. Admission at the cap, with the default pool, is
    /// `tari_core`'s `story_16_22`.
    fn pool_and_table(max_bytes: u128, want: u64) -> (PaymentMempool, ConflictTable) {
        let mut pool = PaymentMempool::with_byte_limit(max_bytes).with_network(NET);
        let mut table = ConflictTable::new();
        for n in 0..want {
            let tx = synthetic(n);
            let coin = tx.nullifier;
            if pool.insert(tx.clone()).is_err() {
                continue;
            }
            if !table.is_full() {
                table.insert(AnyPayment::One(PaymentTransaction { fee: 900_000, ..tx }), vec![coin]);
            }
        }
        (pool, table)
    }

    /// The cap is one constant for every configured size. Smaller than the default: the table is bounded by the pooled coins. Larger: it stops at
    /// `MAX_HELD_CONFLICTS` although the pool holds more.
    #[test]
    fn story_21_15_max_held_conflicts_is_one_figure_whatever_the_configured_pool() {
        let three = u128::from(synthetic(0).wire_size()) * 3;
        let (pool, mut table) = pool_and_table(three, 10);
        assert_eq!((pool.len(), table.len(), table.is_full()), (3, 3, false));
        table.retain_pooled(&PaymentMempool::with_byte_limit(three));
        assert!(table.is_empty(), "no pooled coin, no entry");
        let want = MAX_HELD_CONFLICTS as u64 + 1;
        let (pool, table) = pool_and_table(2 * DEFAULT_MEMPOOL_MAX_BYTES, want);
        assert_eq!((pool.len() as u64, table.len(), table.is_full()), (want, MAX_HELD_CONFLICTS, true));
    }

    #[test]
    #[ignore = "red: DW-1949 a pool configured above the default holds 4097 coins and the conflict table says it is full at 4096: (4097, 4096), not (4097, 4097) (Story 21.20)"]
    fn story_21_15_the_conflict_table_follows_a_larger_configured_pool() {
        let want = MAX_HELD_CONFLICTS as u64 + 1;
        let (pool, table) = pool_and_table(2 * DEFAULT_MEMPOOL_MAX_BYTES, want);
        assert_eq!((pool.len() as u64, table.len() as u64), (want, want), "(pooled coins, conflicts held)");
    }
}

/// **Story 21.20 (D-835, T15): a node says when it is not the chain.** The eight routes a wallet reads carry `synced` and `tip_age_secs`, read from the
/// node's own state: the base node's sync flag (false until its state machine says synced, so a restarted node says false) and the tip header's time.
/// The age is held to the clock around the call, not to a figure, because a test block's timestamp is whatever the template gave it.
mod story_21_20 {
    use std::time::{SystemTime, UNIX_EPOCH};

    use tari_core::base_node::state_machine_service::states::{ListeningInfo, StateInfo, StatusInfo};
    use tari_rpc::base_node_server::BaseNode;
    use tonic::Request;

    use super::*;
    use crate::grpc::{agc_blocks::header_time_of, agc_sync::TIP_AGE_UNKNOWN};

    /// The tip the committed payments are proved on top of.
    const BEFORE: u64 = PRUNED_PAID_AT - 1;

    fn routes() -> Vec<GrpcMethod> {
        vec![
            GrpcMethod::GetVersion,
            GrpcMethod::SubmitAgcPayment,
            GrpcMethod::GetAgcPaymentStatus,
            GrpcMethod::GetAgcCityCounters,
            GrpcMethod::GetAgcTerm,
            GrpcMethod::GetAgcPublicNotes,
            GrpcMethod::GetAgcEncryptedOutputs,
            GrpcMethod::GetAgcCiphertexts,
            GrpcMethod::GetAgcHeaderRange,
            GrpcMethod::GetViewTags,
        ]
    }

    fn status(synced: bool) -> StatusInfo {
        let mut s = StatusInfo::new();
        s.state_info = StateInfo::Listening(ListeningInfo::new(synced, 0, 0, false));
        s
    }

    fn now() -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
    }

    /// One call to each of the eight routes: `(route, synced, tip_age_secs)`, the age checked against the clock around the call and the tip's own time.
    fn read_all(rig: &Rig, wire: &[u8]) -> Vec<(&'static str, Option<bool>, u64)> {
        let tip = rig.driver.tip().unwrap().expect("a tip").height;
        let tip_time = header_time_of(&rig.driver.block_bytes_at(tip).unwrap().expect("the tip block")).expect("a header");
        let mut c = rig.client.clone();
        let rt = &rig.rt;
        let before = now();
        let mut seen = vec![
            {
                let r = rt.block_on(c.submit_agc_payment(tari_rpc::SubmitAgcPaymentRequest { payment: wire.to_vec() })).expect("the pool takes it").into_inner();
                ("SubmitAgcPayment", r.synced, r.tip_age_secs)
            },
            {
                let r = rt
                    .block_on(c.get_agc_payment_status(tari_rpc::AgcPaymentStatusRequest { nullifier: wire[32..64].to_vec(), ..Default::default() }))
                    .unwrap()
                    .into_inner();
                ("GetAgcPaymentStatus", r.synced, r.tip_age_secs)
            },
            {
                let r = rt.block_on(c.get_agc_city_counters(tari_rpc::AgcCityCountersRequest { page: 0 })).unwrap().into_inner();
                ("GetAgcCityCounters", r.synced, r.tip_age_secs)
            },
            {
                let r = rt.block_on(c.get_agc_term(tari_rpc::AgcTermRequest::default())).unwrap().into_inner();
                ("GetAgcTerm", r.synced, r.tip_age_secs)
            },
            {
                let r = rt.block_on(c.get_agc_public_notes(tari_rpc::AgcPublicNotesRequest { start_height: 1, end_height: 2 })).unwrap().into_inner();
                ("GetAgcPublicNotes", r.synced, r.tip_age_secs)
            },
            {
                let r = rt
                    .block_on(c.get_agc_encrypted_outputs(tari_rpc::AgcEncryptedOutputsRequest { start_height: 1, end_height: 2, cursor: None }))
                    .unwrap()
                    .into_inner();
                ("GetAgcEncryptedOutputs", r.synced, r.tip_age_secs)
            },
            {
                let r = rt.block_on(c.get_agc_ciphertexts(tari_rpc::AgcCiphertextsRequest { height: 1, positions: vec![] })).unwrap().into_inner();
                ("GetAgcCiphertexts", r.synced, r.tip_age_secs)
            },
            {
                let r = rt.block_on(c.get_agc_header_range(tari_rpc::AgcHeaderRangeRequest { start_height: 1, end_height: 2 })).unwrap().into_inner();
                ("GetAgcHeaderRange", r.synced, r.tip_age_secs)
            },
        ];
        let after = now();
        for (route, _, age) in &mut seen {
            assert!(
                (before.saturating_sub(tip_time)..=after.saturating_sub(tip_time)).contains(age),
                "{route}: the age {age} is the tip's age by the node's clock ({}..={})",
                before.saturating_sub(tip_time),
                after.saturating_sub(tip_time)
            );
        }
        seen
    }

    fn payment(i: usize) -> &'static [u8] {
        [story_21_8!("payment_one.bin"), story_21_8!("payment_two.bin")][i]
    }

    /// A node behind (its state machine has not said synced), the same node once it says so, and the node restarted on its directory: every one of the
    /// eight replies carries the flag and a true age.
    #[test]
    fn story_21_20_every_wallet_reply_says_whether_the_node_is_synced_and_how_old_its_tip_is() {
        let mut rig = start_node_stamping(tempfile::tempdir().unwrap(), routes(), Default::default(), true);
        mine_to(&mut rig, BEFORE);
        let behind = read_all(&rig, payment(0));
        assert_eq!(behind.len(), 8);
        assert!(behind.iter().all(|(_, synced, _)| *synced == Some(false)), "a node that has not said synced says false on every reply: {behind:?}");

        rig.status_tx.send(status(true)).unwrap();
        let synced = read_all(&rig, payment(1));
        assert!(synced.iter().all(|(_, synced, _)| *synced == Some(true)), "a synced node says true on every reply: {synced:?}");

        // A restart: the new state machine has decided nothing yet, whatever the old one said.
        let Rig { rt, driver, client, _dir, _shutdown, .. } = rig;
        drop(client);
        rt.shutdown_timeout(Duration::from_secs(10));
        drop(driver);
        let restarted = start_node_stamping(_dir, routes(), Default::default(), true);
        let after = read_all(&restarted, payment(0));
        assert!(after.iter().all(|(_, synced, _)| *synced == Some(false)), "a restarted node says false until its first sync decision: {after:?}");
    }

    /// At the genesis the node holds no header it can serve, so it cannot say its tip's age: the age is the named unknown, never zero, and it is not synced.
    #[test]
    fn story_21_20_a_node_that_cannot_read_its_tips_time_says_so_and_a_stamp_less_server_stays_silent() {
        let f = fixture(true, false, vec![GrpcMethod::GetAgcPublicNotes, GrpcMethod::GetAgcHeaderRange]);
        let ask = || tari_rpc::AgcPublicNotesRequest { start_height: 0, end_height: 1 };
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let silent = rt.block_on(f.server.get_agc_public_notes(Request::new(ask()))).unwrap().into_inner();
        assert_eq!((silent.synced, silent.tip_age_secs), (None, 0), "a fixture that predates the stamp sends neither field: a reader reads that as unknown");

        let mut f = f;
        f.server.stamps_sync = true;
        let says = rt.block_on(f.server.get_agc_public_notes(Request::new(ask()))).unwrap().into_inner();
        assert_eq!((says.synced, says.tip_age_secs), (Some(false), TIP_AGE_UNKNOWN));
        // The one stamp covers a refusal the same way: an error carries no stamp.
        let refused = rt.block_on(f.server.get_agc_header_range(Request::new(tari_rpc::AgcHeaderRangeRequest { start_height: 0, end_height: 1 })));
        assert_eq!(refused.unwrap_err().code(), tonic::Code::InvalidArgument);
    }
}
