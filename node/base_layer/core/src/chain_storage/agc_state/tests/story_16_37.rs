// Copyright 2026. The AggoraCoin Project
//
// Story 16.37 (D-823, DW-874, DW-1024; Jawad's F-14.10-J-2): **is a payment proved on one network refused on every other?** Nothing in a payment's statement or in a
// note commitment names the network; the only defence is that a proof names a note-tree root and another network's tree should not hold that root. This is the test.
//
// ⭐ **Story 16.38 (D-824 section 1, DW-1024) closed it: each network's note tree starts from its own first leaf**, so the case below is no longer ignored. The fixture was re-made
// for it: the payments are proved against EACH network's own tree (its first leaf, then the same five coinbase notes), one pair per network, so "proved on A" is real for all
// three networks and the six directed pairs are all offered. (Story 16.37 itself touched no circuit, statement, note commitment, transaction format, genesis, `mechanisms.md`,
// validity rule or key; it was a test that found the bug, and committed the case ignored while it failed.)
//
// What it builds: LocalNet, TestNet and MainNet from ONE miner key (`miner_pk.bin`, the wallet that made the fixture) and the same coinbase sequence, each through the real
// `AgcChainState` with the REAL `PaymentValidator` (the committed verification key). Only what a network itself sets differs (its epoch length, its coinbase maturity, its
// genesis); each is read from `ConsensusConstants` by symbol. The proof of work is clamped to difficulty 1 on all three (the rules are the network's own otherwise), exactly as
// LocalNet's already is, so a MainNet chain of about 1,650 blocks is buildable in a test.
//
// The payments (`tests/data/story_16_37/`, made by `write_the_story_16_37_fixture` in `agc_node`, ignored, needs the pinned prover) are REAL: for each network, a one-input and a
// two-input payment of coinbase notes of that miner key, proved against the note-tree root of THAT network's tree (its first leaf, then the first K coinbase notes) and claiming
// epoch 0. A statement is the same kind of bytes on every network, so "proved on A" is shown by A's own chain holding that root in its own window at an epoch-0 height (the
// positive control), and then the same bytes are offered to B.
//
// Both doors: admission (`AgcMempool::submit_from`, the path a peer's payment takes) and a block (`apply_block`). A refusal counts only if it is the ROOT check (`RootNotInWindow`) or
// the EPOCH check (`WrongEpoch`), both made before any proof is verified; any other refusal is a failed test.
//   cd node && cargo test --release -p tari_core --lib -- --test-threads=1 story_16_37
//   regenerate the committed tables: AGC_WRITE_16_37=1 on the same command.
use std::{collections::BTreeMap, sync::OnceLock};

use sha2::{Digest, Sha256};
use tari_transaction_components::consensus::ConsensusConstants;

use super::*;
use crate::{
    agc_service::{
        junk_defence::Origin,
        mempool::{AgcMempool, AgcMempoolError},
    },
    chain_storage::roots::ROOT_WINDOW_LEN,
    validation::payment::{AnyPayment, TwoInputPayment},
};

macro_rules! fixture_file {
    ($name:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/story_16_37/", $name)) as &'static [u8]
    };
}

/// The three networks' file-name stems (the order of [`NETWORKS`]).
const STEMS: [&str; 3] = ["localnet", "testnet", "mainnet"];

const REGENERATE: &str = "cd node && AGC_PLONK_DIR=$HOME/.agc-plonk cargo test --release -p agc_node --no-default-features --lib write_the_story_16_37_fixture -- --ignored --nocapture --test-threads=1";
const SUMS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/story_16_37/SHA256SUMS"));
const ROOTS_MD: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../testnet/results/story-16-37/roots.md"));
const RESULT_MD: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../testnet/results/story-16-37/result.md"));

const NETWORKS: [Network; 3] = [Network::LocalNet, Network::TestNet, Network::MainNet];

fn net_name(n: Network) -> &'static str {
    match n {
        Network::LocalNet => "LocalNet",
        Network::TestNet => "TestNet",
        Network::MainNet => "MainNet",
        _ => unreachable!("AGC has three networks"),
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn short(f: &Field) -> String {
    hex(&f[..6])
}

// ---- the fixture -----------------------------------------------------------------------------------------------------------------------

/// One network's pair of payments, proved against that network's own tree.
struct NetPayments {
    one: PaymentTransaction,
    two: TwoInputPayment,
}

struct Fixture {
    pk: Field,
    /// By network, in [`NETWORKS`] order.
    pay: [NetPayments; 3],
    /// The number of coinbase notes the payments' trees hold besides the first leaf, read from the manifest (the generator's own count).
    leaves: u64,
}

fn fixture() -> Fixture {
    let all: [(&str, &[u8]); 9] = [
        ("manifest.json", fixture_file!("manifest.json")),
        ("miner_pk.bin", fixture_file!("miner_pk.bin")),
        ("payment_one_localnet.bin", fixture_file!("payment_one_localnet.bin")),
        ("payment_two_localnet.bin", fixture_file!("payment_two_localnet.bin")),
        ("payment_one_testnet.bin", fixture_file!("payment_one_testnet.bin")),
        ("payment_two_testnet.bin", fixture_file!("payment_two_testnet.bin")),
        ("payment_one_mainnet.bin", fixture_file!("payment_one_mainnet.bin")),
        ("payment_two_mainnet.bin", fixture_file!("payment_two_mainnet.bin")),
        ("SHA256SUMS-is-the-list", b""),
    ];
    for (name, bytes) in &all[..8] {
        let got = hex(&Sha256::digest(bytes));
        let want = SUMS.lines().find_map(|l| l.strip_suffix(&format!("  {name}"))).unwrap_or_else(|| panic!("SHA256SUMS commits no sha256 for {name}"));
        assert_eq!(got, want, "the fixture file {name} was edited: restore it, or regenerate with: {REGENERATE}");
    }
    assert_eq!(SUMS.lines().count(), 8, "SHA256SUMS lists exactly the eight fixture files");
    let manifest: serde_json::Value = serde_json::from_slice(fixture_file!("manifest.json")).unwrap();
    let pay = |one: &[u8], two: &[u8], stem: &str| {
        let one = PaymentTransaction::from_wire_bytes(one).expect("a one-input payment");
        let two = TwoInputPayment::from_wire_bytes(two).expect("a two-input payment");
        assert_eq!(one.root, two.root, "{stem}: both payments are proved against the same root");
        assert_eq!((one.epoch, two.epoch), (0, 0), "{stem}: both claim epoch 0");
        assert_eq!(hex(&one.root), manifest["networks"][stem]["root"].as_str().unwrap(), "{stem}: the manifest names the root");
        NetPayments { one, two }
    };
    Fixture {
        pk: fixture_file!("miner_pk.bin").try_into().expect("32 bytes"),
        pay: [
            pay(fixture_file!("payment_one_localnet.bin"), fixture_file!("payment_two_localnet.bin"), "localnet"),
            pay(fixture_file!("payment_one_testnet.bin"), fixture_file!("payment_two_testnet.bin"), "testnet"),
            pay(fixture_file!("payment_one_mainnet.bin"), fixture_file!("payment_two_mainnet.bin"), "mainnet"),
        ],
        leaves: manifest["leaves_in_the_tree"].as_u64().unwrap(),
    }
}

// ---- one chain per network -------------------------------------------------------------------------------------------------------------

/// The network's own rules with the proof of work clamped to difficulty 1 (what LocalNet's constants already do). Nothing else is changed.
fn rules_of(net: Network) -> BaseNodeConsensusManager {
    BaseNodeConsensusManager::builder(net)
        .add_consensus_constants(
            ConsensusConstantsBuilder::new(net)
                .clear_proof_of_work()
                .add_proof_of_work(ALGO, PowAlgorithmConstants {
                    min_difficulty: Difficulty::min(),
                    max_difficulty: Difficulty::min(),
                    target_time: 60,
                })
                .build(),
        )
        .build()
        .expect("rules")
}

type RealState = AgcChainState<PaymentValidator>;

fn open_state(net: Network) -> RealState {
    let v = PaymentValidator::new().expect("the real verifier");
    let mut s = AgcChainState::open_with(net, rules_of(net), Box::new(MemAtomicStore::new()), v, randomx()).expect("open");
    s.apply_genesis().expect("genesis");
    s
}

fn coinbase_for(pk: Field, height: u64) -> CoinbaseOutput {
    CoinbaseOutput::new(pk, tag(height)).expect("canonical pk")
}

/// A block on `s`'s tip carrying these payments. `unchecked` builds it WITHOUT the preview's judgement (so a block the state must refuse can exist).
fn block_on(s: &mut RealState, net: Network, pk: Field, one: Vec<PaymentTransaction>, two: Vec<TwoInputPayment>, unchecked: bool) -> AgcBlock {
    let tip = s.tip().unwrap().expect("a tip");
    let cb = coinbase_for(pk, tip.height + 1);
    let body = AgcBlockBody { #[cfg(feature = "test-list7")] test_seventh: Vec::new(),
        coinbase: Some(cb),
        payments: one,
        awards: Vec::new(),
        cancels: Vec::new(),
        stage_actions: Vec::new(),
        foundation_payments: Vec::new(),
        term_items: Vec::new(),
        two_input_payments: two,
    };
    let (note_root, body_root) = if unchecked {
        let matured = s.matured_coinbase(tip.height + 1).expect("matured");
        let leaves = body.note_leaves_for_network(net, tip.height + 1, matured.as_ref()).expect("leaves");
        s.stage_roots(&tip, &body, &leaves, 0).expect("roots")
    } else {
        let p = s.preview_body(&body, 1_000).expect("preview");
        (p.note_root, p.body_root)
    };
    let mut header = header_for(s, note_root, body_root);
    let hash = header.merge_mining_hash_for_network(net);
    header.pow = monero_pow_for(&rules_of(net), header.height, hash, &seed_for_height(1), None);
    AgcBlock { header, body }
}

fn extend_one(s: &mut RealState, net: Network, pk: Field) -> AgcBlock {
    let b = block_on(s, net, pk, Vec::new(), Vec::new(), false);
    s.apply_block(&b).expect("a valid empty block");
    b
}

/// One network's facts, every one read from code by symbol.
#[derive(Clone, Copy)]
struct Facts {
    net: Network,
    maturity: u64,
    epoch_len: u64,
}

fn facts(net: Network) -> Facts {
    Facts { net, maturity: ConsensusConstants::agc_coinbase_maturity(net), epoch_len: ConsensusConstants::agc_blocks_per_epoch(net) }
}

// ---- what the offers answer ------------------------------------------------------------------------------------------------------------

/// A refusal's name: the variant, with no fields.
fn variant(reason: &RejectReason) -> String {
    let d = format!("{reason:?}");
    d.split(|c: char| c == ' ' || c == '(' || c == '{').next().unwrap().to_string()
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Verdict {
    Accepted,
    Refused(String),
    Other(String),
}

impl Verdict {
    fn text(&self) -> String {
        match self {
            Verdict::Accepted => "ACCEPTED".into(),
            Verdict::Refused(n) => format!("refused: {n}"),
            Verdict::Other(n) => format!("refused for another reason: {n}"),
        }
    }

    /// The only refusals that count as the network (or time) separating the payment: the root check and the epoch check, made before any proof is verified.
    fn is_the_named_separation(&self) -> bool {
        matches!(self, Verdict::Refused(n) if n == "RootNotInWindow" || n == "WrongEpoch")
    }
}

fn admission(s: &RealState, net: Network, tx: AnyPayment) -> Verdict {
    let mut pool = AgcMempool::new(PaymentValidator::new().expect("the real verifier")).with_network(net);
    match pool.submit_from(&Origin::Peer(vec![9u8]), tx, s, 0).result {
        Ok(_) => Verdict::Accepted,
        Err(AgcMempoolError::Rejected(r)) => Verdict::Refused(variant(&r)),
        Err(e) => Verdict::Other(format!("{e:?}")),
    }
}

/// The block door, refusal half: the block is built without the preview's judgement and OFFERED to `apply_block`; a refusal must leave the state exactly where it was.
fn block_refusal(s: &mut RealState, net: Network, pk: Field, one: Vec<PaymentTransaction>, two: Vec<TwoInputPayment>) -> Verdict {
    let block = block_on(s, net, pk, one, two, true);
    let (tip, root) = (s.tip_height().unwrap(), s.note_root().unwrap());
    let verdict = match s.apply_block(&block) {
        Ok(_) => Verdict::Accepted,
        Err(AgcStateError::Payment { reason, .. }) | Err(AgcStateError::TwoInputPayment { reason, .. }) => Verdict::Refused(variant(&reason)),
        Err(e) => Verdict::Other(format!("{e:?}")),
    };
    if verdict != Verdict::Accepted {
        assert_eq!((s.tip_height().unwrap(), s.note_root().unwrap()), (tip, root), "a refused block changes nothing");
    }
    verdict
}

/// The block door, would-accept half, on a state that must not move: the preview judges a template the way an apply would
/// (`agc_state_preview_judges_the_template_the_way_an_apply_would`). The real apply is made by `probe_apply`, on a replay.
fn block_preview(s: &mut RealState, one: Vec<PaymentTransaction>, two: Vec<TwoInputPayment>) -> Verdict {
    let body = AgcBlockBody { #[cfg(feature = "test-list7")] test_seventh: Vec::new(),
        coinbase: Some(CoinbaseOutput::new(small(1), tag(1)).unwrap()),
        payments: one,
        awards: Vec::new(),
        cancels: Vec::new(),
        stage_actions: Vec::new(),
        foundation_payments: Vec::new(),
        term_items: Vec::new(),
        two_input_payments: two,
    };
    match s.preview_body(&body, 1_000) {
        Ok(_) => Verdict::Accepted,
        Err(AgcStateError::Payment { reason, .. }) | Err(AgcStateError::TwoInputPayment { reason, .. }) => Verdict::Refused(variant(&reason)),
        Err(e) => Verdict::Other(format!("{e:?}")),
    }
}

// ---- the run ---------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Row {
    /// The network the chain being offered to is.
    net: &'static str,
    /// The network the payment was PROVED on (the payments of the fixture's pair of that network).
    from: &'static str,
    when: String,
    tip: u64,
    door: &'static str,
    shape: &'static str,
    verdict: Verdict,
}

struct Chain {
    facts: Facts,
    /// The note-tree root after each height, 0..=length.
    roots: Vec<Field>,
    /// The height at which this network's OWN payments' root is current on this chain (`None` if it never is).
    h_root: Option<u64>,
    rows: Vec<Row>,
    blocks: Vec<AgcBlock>,
}

struct Run {
    /// Each network's own fixture root, in [`NETWORKS`] order.
    fixture_roots: [Field; 3],
    chains: Vec<Chain>,
    length: u64,
}

/// Pass one: the PURE chain (coinbase blocks only) of each network, every root recorded, and the non-moving probes made at the heights that matter: the tip just before the
/// root of the fixture's payments exists, the tip at which it first does, and the tip at which it has left the window. At each, the payments proved on EVERY network are offered.
fn pass_one() -> Run {
    let fx = fixture();
    let fixture_roots = [fx.pay[0].one.root, fx.pay[1].one.root, fx.pay[2].one.root];
    let all: Vec<Facts> = NETWORKS.iter().map(|n| facts(*n)).collect();
    // At least the longest maturity plus the window, and past the first epoch boundary of the shortest epoch; the fixture's root enters a window at height
    // `leaves + maturity`, so the run goes `ROOT_WINDOW_LEN` past the latest of those.
    let longest_maturity = all.iter().map(|f| f.maturity).max().unwrap();
    let shortest_epoch = all.iter().map(|f| f.epoch_len).min().unwrap();
    let length = (fx.leaves + longest_maturity + ROOT_WINDOW_LEN + 1).max(longest_maturity + ROOT_WINDOW_LEN).max(shortest_epoch + 1);
    let mut chains = Vec::new();
    for (own, f) in all.into_iter().enumerate() {
        let mut s = open_state(f.net);
        let mut roots = vec![root_now(&s)];
        let (mut h_root, mut rows, mut blocks) = (None, Vec::new(), Vec::new());
        let expected_h_root = fx.leaves + f.maturity;
        for height in 1..=length {
            // Probes at the tip BEFORE the next block is built, so the offered payment lands in block `tip + 1`.
            let tip = height - 1;
            if tip == expected_h_root - 1 {
                probe(&mut s, &fx, f, tip, "before its root exists", &mut rows);
            }
            if tip == expected_h_root {
                assert_eq!(fixture_roots[own], roots[tip as usize], "{}: this network's own fixture root is its own root of height {tip} (leaf 0, then {} coinbase notes, maturity {})", net_name(f.net), fx.leaves, f.maturity);
                h_root = Some(tip);
                probe(&mut s, &fx, f, tip, "root current (earliest)", &mut rows);
            }
            if tip == expected_h_root + ROOT_WINDOW_LEN {
                probe(&mut s, &fx, f, tip, "root left the window", &mut rows);
            }
            blocks.push(extend_one(&mut s, f.net, fx.pk));
            roots.push(root_now(&s));
        }
        chains.push(Chain { facts: f, roots, h_root, rows, blocks });
    }
    Run { fixture_roots, chains, length }
}

/// The non-moving probes at the current tip: the payments proved on each of the three networks, both shapes, both doors.
fn probe(s: &mut RealState, fx: &Fixture, f: Facts, tip: u64, when: &str, rows: &mut Vec<Row>) {
    let name = net_name(f.net);
    for (i, from) in NETWORKS.iter().enumerate() {
        let from = net_name(*from);
        for (shape, one) in [("one-input", true), ("two-input", false)] {
            let tx: AnyPayment = if one { fx.pay[i].one.clone().into() } else { fx.pay[i].two.clone().into() };
            rows.push(Row { net: name, from, when: when.into(), tip, door: "admission", shape, verdict: admission(s, f.net, tx) });
            let (o, t) = if one { (vec![fx.pay[i].one.clone()], Vec::new()) } else { (Vec::new(), vec![fx.pay[i].two.clone()]) };
            // Block door: a refusal is offered to `apply_block` itself; an acceptance cannot be (it would move the pure chain), so the preview judges it here and
            // `story_16_37_the_block_door_applies_*` applies it on a replay.
            let v = block_refusal_or_preview(s, f.net, fx.pk, o, t);
            rows.push(Row { net: name, from, when: when.into(), tip, door: "block", shape, verdict: v });
        }
    }
}

/// Offer the block to `apply_block` only if the preview says it would be refused (so the pure chain never moves); report what the preview says if it would pass.
fn block_refusal_or_preview(s: &mut RealState, net: Network, pk: Field, one: Vec<PaymentTransaction>, two: Vec<TwoInputPayment>) -> Verdict {
    match block_preview(s, one.clone(), two.clone()) {
        Verdict::Accepted => Verdict::Accepted,
        _ => block_refusal(s, net, pk, one, two),
    }
}

fn run() -> &'static Run {
    static R: OnceLock<Run> = OnceLock::new();
    R.get_or_init(pass_one)
}

// ---- T1: the roots ---------------------------------------------------------------------------------------------------------------------

/// This network's first leaf, the node's own derivation (the test reads it by symbol).
fn tari_first_leaf(net: Network) -> Field {
    crate::blocks::genesis_block::network_leaf(net)
}

/// Groups `(height_a, height_b)` pairs into runs (consecutive on both sides) for a compact table.
fn runs(pairs: &[(u64, u64)]) -> Vec<((u64, u64), (u64, u64))> {
    let mut out: Vec<((u64, u64), (u64, u64))> = Vec::new();
    for &(a, b) in pairs {
        match out.last_mut() {
            Some(((_, a1), (_, b1))) if *a1 + 1 == a && *b1 + 1 == b => {
                *a1 = a;
                *b1 = b;
            },
            _ => out.push(((a, a), (b, b))),
        }
    }
    out
}

fn roots_table(r: &Run) -> String {
    let mut out = String::new();
    out.push_str("# Story 16.37: the note-tree roots of three chains built from one miner key (as re-made by Story 16.38)\n\n");
    out.push_str("Generated by `story_16_37` (`AGC_WRITE_16_37=1` rewrites it); the test asserts the committed copy equals what it computes. `[CANDIDATE]`; nothing clears I-9.\n\n");
    out.push_str(&format!("One miner key, one coinbase sequence, {} blocks on every network (the longest maturity plus `ROOT_WINDOW_LEN` ({ROOT_WINDOW_LEN}) plus the fixture's leaf count, past the first epoch boundary of the shortest epoch).\n\n", r.length));
    out.push_str("| network | coinbase maturity | blocks an epoch | height at which its own payments' root is current | that root (first 6 bytes) | its first leaf (first 6 bytes) |\n|---|---|---|---|---|---|\n");
    for (i, c) in r.chains.iter().enumerate() {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} |\n",
            net_name(c.facts.net),
            c.facts.maturity,
            c.facts.epoch_len,
            c.h_root.map_or("never".into(), |h| h.to_string()),
            short(&r.fixture_roots[i]),
            short(&tari_first_leaf(c.facts.net))
        ));
    }
    out.push_str(&format!("\nEach network's payments are proved against the root of ITS tree: its first leaf at index 0, then the first {} coinbase notes.\n", fixture().leaves));
    out.push_str("\n## Roots shared by two networks\n\nA root is listed once per run of consecutive heights on both chains. Since Story 16.38 there are none: every network's tree starts from its own first leaf, so no root of one equals a root of another, the empty-tree roots of the first blocks included (Story 16.37 found twelve to 213 shared roots a pair, the first run being the empty tree).\n");
    for i in 0..r.chains.len() {
        for j in (i + 1)..r.chains.len() {
            let (a, b) = (&r.chains[i], &r.chains[j]);
            let by_root = |c: &Chain| {
                let mut m: BTreeMap<Field, Vec<u64>> = BTreeMap::new();
                for (h, root) in c.roots.iter().enumerate() {
                    m.entry(*root).or_default().push(h as u64);
                }
                m
            };
            let (ma, mb) = (by_root(a), by_root(b));
            let mut pairs: Vec<(u64, u64)> = Vec::new();
            for (root, ha) in &ma {
                if let Some(hb) = mb.get(root) {
                    for (x, y) in ha.iter().zip(hb.iter()) {
                        pairs.push((*x, *y));
                    }
                }
            }
            pairs.sort();
            let shared = pairs.len();
            out.push_str(&format!("\n### {} and {}: {} shared roots (height on {} = height on {})\n\n", net_name(a.facts.net), net_name(b.facts.net), shared, net_name(a.facts.net), net_name(b.facts.net)));
            for ((a0, a1), (b0, b1)) in runs(&pairs) {
                out.push_str(&format!("- {} {a0}..={a1} = {} {b0}..={b1}\n", net_name(a.facts.net), net_name(b.facts.net)));
            }
        }
    }
    out.push_str("\n## Root after selected heights (first 6 bytes)\n\n| height | LocalNet | TestNet | MainNet |\n|---|---|---|---|\n");
    let mut heights: Vec<u64> = vec![0, 1, 2, 3, 4, 5, 9, 10, 11];
    for c in &r.chains {
        if let Some(h) = c.h_root {
            heights.extend([h, h + 1]);
        }
    }
    heights.sort();
    heights.dedup();
    for h in heights {
        let cell = |c: &Chain| c.roots.get(h as usize).map_or("-".into(), short);
        out.push_str(&format!("| {h} | {} | {} | {} |\n", cell(&r.chains[0]), cell(&r.chains[1]), cell(&r.chains[2])));
    }
    out
}

fn check_or_write(path: &str, computed: &str, committed: &str) {
    if std::env::var_os("AGC_WRITE_16_37").is_some() {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../testnet/results/story-16-37").join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, computed).unwrap();
        println!("wrote {}", p.display());
    } else {
        assert_eq!(computed, committed, "{path} differs from what the test computes: a change in coinbase derivation, a constant or the fixture shows up here. Re-run with AGC_WRITE_16_37=1 and read the diff");
    }
}

/// **T1.** The three chains' roots; the table is committed and the test asserts it. ⭐ Story 16.38 (DW-1024): **no two networks share a root, at any height**, the empty-tree
/// roots of the first blocks included, because each tree starts from its own first leaf. (Story 16.37 found 12 to 213 shared roots a pair.)
#[test]
fn story_16_37_the_roots_three_networks_share_are_listed_and_the_table_is_the_committed_one() {
    let r = run();
    let table = roots_table(r);
    println!("{table}");
    check_or_write("roots.md", &table, ROOTS_MD);
    for i in 0..r.chains.len() {
        for j in (i + 1)..r.chains.len() {
            let (a, b) = (&r.chains[i], &r.chains[j]);
            let in_a: std::collections::BTreeSet<&Field> = a.roots.iter().collect();
            let shared: Vec<u64> = b.roots.iter().enumerate().filter(|(_, root)| in_a.contains(root)).map(|(h, _)| h as u64).collect();
            assert!(shared.is_empty(), "{} and {} share a note-tree root at {}'s heights {shared:?}", net_name(a.facts.net), net_name(b.facts.net), net_name(b.facts.net));
        }
    }
    // Each network's own fixture root exists on that network, at maturity + leaves.
    for c in &r.chains {
        assert_eq!(c.h_root, Some(fixture().leaves + c.facts.maturity), "{}: the fixture's root is current at leaves + maturity", net_name(c.facts.net));
    }
}

// ---- T2: the payments ------------------------------------------------------------------------------------------------------------------

fn result_table(r: &Run) -> String {
    let mut out = String::new();
    out.push_str("# Story 16.37: what each network answers to the fixture's payments (as re-made by Story 16.38)\n\nGenerated by `story_16_37` (`AGC_WRITE_16_37=1` rewrites it). The payments proved on each network are offered to every network: a statement names a root, an epoch and a nullifier, no network; what separates the networks is that each tree starts from its own first leaf, so a root proved on one is in no other's window.\n\n");
    out.push_str("| offered to | proved on | when (its tip) | tip | door | payment | answer |\n|---|---|---|---|---|---|---|\n");
    for c in &r.chains {
        for row in &c.rows {
            out.push_str(&format!("| {} | {} | {} | {} | {} | {} | {} |\n", row.net, row.from, row.when, row.tip, row.door, row.shape, row.verdict.text()));
        }
    }
    out
}

/// A row by the network offered to, the network the payment was proved on, situation, door and shape.
fn row<'a>(r: &'a Run, net: Network, from: Network, when: &str, door: &str, shape: &str) -> &'a Row {
    r.chains
        .iter()
        .find(|c| c.facts.net == net)
        .unwrap()
        .rows
        .iter()
        .find(|x| x.from == net_name(from) && x.when == when && x.door == door && x.shape == shape)
        .unwrap_or_else(|| panic!("no row for {} <- {} / {when} / {door} / {shape}", net_name(net), net_name(from)))
}

/// The committed answer table is exactly what the chains say today.
#[test]
fn story_16_37_the_answer_table_is_the_committed_one() {
    let r = run();
    let table = result_table(r);
    println!("{table}");
    check_or_write("result.md", &table, RESULT_MD);
}

/// Every payment, proved on any network, is refused BEFORE its root exists on a network and AFTER it has left the window: the root window and the epoch do their work in time.
/// A refusal for any other reason fails.
#[test]
fn story_16_37_a_payment_is_refused_by_name_before_its_root_exists_and_after_it_left_the_window() {
    let r = run();
    for c in &r.chains {
        for row in &c.rows {
            if row.when == "before its root exists" || row.when == "root left the window" {
                assert!(row.verdict.is_the_named_separation(), "{} <- {} {} {} {}: {:?}", row.net, row.from, row.when, row.door, row.shape, row.verdict);
            }
        }
    }
}

/// The positive control: on EACH network, at its own earliest root height and in its first epoch, the real payments proved on THAT network are ACCEPTED through the real
/// verifier, at admission and by the block's judgement. Without it a refusal elsewhere could be a malformed input.
#[test]
fn story_16_37_the_positive_control_the_payments_are_accepted_on_the_network_that_made_them() {
    let r = run();
    for net in NETWORKS {
        for shape in ["one-input", "two-input"] {
            for door in ["admission", "block"] {
                let row = row(r, net, net, "root current (earliest)", door, shape);
                assert_eq!(row.verdict, Verdict::Accepted, "the positive control on {}, {door}, {shape}: {:?}", net_name(net), row.verdict);
            }
        }
    }
}

/// The block door really applies. On a replay of each network's own blocks to the height its root first exists, a block carrying that network's payments is APPLIED by
/// `apply_block` through the real verifier, and the nullifiers are spent.
#[test]
fn story_16_37_the_block_door_applies_what_the_preview_accepted() {
    let r = run();
    let fx = fixture();
    for (i, c) in r.chains.iter().enumerate() {
        let own = &fx.pay[i];
        let accepts = c.rows.iter().any(|x| x.door == "block" && x.from == net_name(c.facts.net) && x.when == "root current (earliest)" && x.verdict == Verdict::Accepted);
        assert!(accepts, "{}: the preview accepts its own payments at its earliest root height", net_name(c.facts.net));
        let h = c.h_root.unwrap();
        let mut s = open_state(c.facts.net);
        for b in &c.blocks[..h as usize] {
            s.apply_block(b).expect("the pure chain replays");
        }
        assert_eq!(s.tip_height().unwrap(), Some(h));
        let block = block_on(&mut s, c.facts.net, fx.pk, vec![own.one.clone()], vec![own.two.clone()], true);
        s.apply_block(&block).unwrap_or_else(|e| panic!("{}: the preview accepted both payments but the block was refused: {e:?}", net_name(c.facts.net)));
        for nf in [own.one.nullifier, own.two.nf_a, own.two.nf_b] {
            assert!(s.nullifiers().unwrap().contains(&nf).unwrap(), "{}: spent by the block", net_name(c.facts.net));
        }
    }
}

/// ⭐ **THE TEST THE STORY EXISTS FOR (DW-874, DW-1024), green since Story 16.38.** A one-input and a two-input payment proved on one network (against that network's own
/// tree) is refused, at admission and inside a block, by every network other than the one it was proved on: all six directed pairs, both shapes, both doors, at the three
/// heights probed, and the refusal is the root check (`RootNotInWindow`) or, once the window has passed, the epoch check, named.
///
/// ⛔ It was committed `#[ignore = "DW-1024: ..."]` by Story 16.37 because it failed: the three networks' trees passed through the same roots, so a payment proved on one was
/// ACCEPTED by the others (`replay.md`). Story 16.38 starts each tree from a leaf only that network has.
#[test]
fn story_16_37_a_payment_proved_on_one_network_is_refused_on_every_other() {
    let r = run();
    let mut accepted: Vec<String> = Vec::new();
    let mut checked = 0usize;
    for a in NETWORKS {
        // "Proved on A": A's own chain holds the root and accepts the payment at A's own earliest height (the positive control), in its first epoch.
        for shape in ["one-input", "two-input"] {
            let own = row(r, a, a, "root current (earliest)", "admission", shape);
            assert_eq!(own.verdict, Verdict::Accepted, "{} {shape}: the payment is accepted on the network that made it", net_name(a));
        }
        for b in NETWORKS {
            if a == b {
                continue;
            }
            for when in ["before its root exists", "root current (earliest)", "root left the window"] {
                for door in ["admission", "block"] {
                    for shape in ["one-input", "two-input"] {
                        let v = &row(r, b, a, when, door, shape).verdict;
                        checked += 1;
                        // At B's own earliest root height the epoch is still the first, so the ONLY thing that can refuse is the root: that is the refusal that names the network.
                        let named = if when == "root current (earliest)" { matches!(v, Verdict::Refused(n) if n == "RootNotInWindow") } else { v.is_the_named_separation() };
                        if !named {
                            accepted.push(format!("{} -> {} at {}'s {when} ({door}, {shape}): {}", net_name(a), net_name(b), net_name(b), v.text()));
                        }
                    }
                }
            }
        }
    }
    assert_eq!(checked, 6 * 3 * 2 * 2, "six directed pairs, three heights, two doors, two shapes");
    assert!(accepted.is_empty(), "a payment proved on one network is not refused on another:\n{}", accepted.join("\n"));
}
