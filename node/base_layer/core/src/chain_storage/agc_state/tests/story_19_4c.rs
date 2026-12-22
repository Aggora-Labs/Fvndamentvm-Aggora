// Copyright 2026. The AggoraCoin Project
//
// Story 19.4c (D-905 question 3; DW-1314, DW-1315): **key churn on a competing branch delays no reorg, and a key cycle is measured.** Node policy
// on the RandomX build budget only: what a header or block must be is unchanged. Its figures are `testnet/results/story-19-4c/RESULTS.md`.
//
// The node under test runs the real header authentication, real RandomX and the real seed budget; the adoption tests drive it through the real
// `AgcSynchronizer` and `ChainModelHost`. The chains a peer serves are fixtures: their builder is told each header is already measured (as in
// `story_19_4.rs`), so building them costs no RandomX. Every assertion is a count; none is a wall time.
//
//   cd node && cargo test --release --no-default-features -p tari_core --lib -- --test-threads=1 --nocapture story_19_4c_
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use async_trait::async_trait;

use super::{
    pow_gate::{SeedAdmission, SeedEvent, SEED_BUCKET_BURST, SEED_CREDIT_CAP, SEED_DIALLED_BURST, SEED_REFILL},
    *,
};
use crate::{
    base_node::sync::agc_sync::{AgcSyncError, AgcSyncOutcome, AgcSyncPeer, AgcSynchronizer},
    chain_storage::{
        agc_selector::{agc_state_dir_in, ChainModel, ChainModelHost},
        chain_model_driver::ChainModelDriver,
    },
    proto,
};

/// `agc_node`'s default `base_node.max_randomx_vms`.
const NODE_VM_SLOTS: usize = 5;
const PEER: [u8; 32] = [194; 32];

fn seed_hex(n: u64) -> String {
    format!("{n:064x}")
}

fn key(seed: &str) -> Vec<u8> {
    hex::decode(seed).unwrap()
}

/// The key of the node's own (honest) blocks.
fn honest_key() -> String {
    seed_hex(1)
}

fn fresh_state(rules: BaseNodeConsensusManager, factory: RandomXFactory) -> AgcChainState<ModelCheck> {
    let mut s = AgcChainState::open_with(NET, rules, Box::new(MemAtomicStore::new()), ModelCheck::default(), factory).expect("open");
    s.apply_genesis().expect("genesis");
    s
}

/// Applies `block` to a fixture builder, telling it the header is already measured: no RandomX is spent.
fn apply_measured(s: &mut AgcChainState<ModelCheck>, block: &AgcBlock, achieved: u64) {
    s.verified.lock().unwrap().insert(block.header.hash_for_network(NET), achieved);
    s.apply_block(block).expect("a valid fixture block");
}

/// `base` (blocks from height 1) followed by one empty block per key of `keys`.
fn chain_on(base: &[AgcBlock], keys: &[String], coinbase_base: u64) -> Vec<AgcBlock> {
    let mut s = fresh_state(rules(), RandomXFactory::new(1));
    for block in base {
        apply_measured(&mut s, block, 1);
    }
    let mut chain = base.to_vec();
    for (i, seed) in keys.iter().enumerate() {
        let mut block = build(&mut s, Build::new(Vec::new(), coinbase_base + i as u64));
        block.header.pow = monero_pow_for(&rules(), block.header.height, block.header.merge_mining_hash_for_network(NET), seed, None);
        apply_measured(&mut s, &block, 1);
        chain.push(block);
    }
    assert_eq!(s.hooks.pow_verifications.get(), 0, "the fixture cost no RandomX hash");
    chain
}

fn headers_of(blocks: &[AgcBlock]) -> Vec<Vec<u8>> {
    blocks.iter().map(|b| borsh::to_vec(&b.header).unwrap()).collect()
}

fn count(events: &[SeedEvent], what: SeedEvent) -> usize {
    events.iter().filter(|e| **e == what).count()
}

fn earns(events: &[SeedEvent]) -> usize {
    events.iter().filter(|e| matches!(e, SeedEvent::Earned { .. })).count()
}

// ---- the node under test and the peer it syncs from ----------------------------------------------------------------------------

/// A peer that serves one chain from memory: `blocks[i]` is the block at height `i + 1`.
struct MemoryPeer {
    genesis: FixedHash,
    blocks: Vec<AgcBlock>,
}

impl MemoryPeer {
    fn new(blocks: Vec<AgcBlock>) -> Self {
        Self { genesis: blocks[0].header.prev_hash, blocks }
    }

    fn hash_at(&self, height: u64) -> Option<FixedHash> {
        match height.checked_sub(1) {
            None => Some(self.genesis),
            Some(i) => self.blocks.get(i as usize).map(|b| b.header.hash_for_network(NET)),
        }
    }

    fn range(&self, start: u64, count: u64) -> &[AgcBlock] {
        let from = (start as usize - 1).min(self.blocks.len());
        let to = (from + count as usize).min(self.blocks.len());
        &self.blocks[from..to]
    }
}

#[async_trait]
impl AgcSyncPeer for MemoryPeer {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        let height = self.blocks.len() as u64;
        Ok(Some((height, self.hash_at(height).unwrap())))
    }

    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        Ok(points.into_iter().find(|(h, hash)| self.hash_at(*h) == Some(*hash)).map(|(h, _)| h))
    }

    async fn headers(&self, start: u64, count: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        Ok(self.range(start, count).iter().map(|b| proto::core::AgcBlockHeader::from(&b.header)).collect())
    }

    async fn blocks(&self, start: u64, count: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        Ok(self.range(start, count).iter().map(|b| proto::core::AgcBlock::try_from(b).expect("a block converts")).collect())
    }

    fn origin(&self) -> Option<Vec<u8>> {
        Some(PEER.to_vec())
    }
}

struct Node {
    host: Arc<ChainModelHost>,
    factory: RandomXFactory,
    budget: Arc<SeedAdmission>,
    _dir: tempfile::TempDir,
}

/// A real host holding `own`, applied as this node's own work (nothing is charged to a peer).
fn node_with(own: &[AgcBlock]) -> Node {
    let factory = RandomXFactory::new(NODE_VM_SLOTS);
    let dir = tempfile::tempdir().unwrap();
    let (budget_tx, budget_rx) = std::sync::mpsc::channel();
    let (host_factory, data_dir) = (factory.clone(), dir.path().to_path_buf());
    let host = Arc::new(
        ChainModelHost::start_with(agc_state_dir_in(dir.path()), move || {
            let model = ChainModel::select(NET, rules(), &data_dir, LMDBConfig::default(), host_factory)?;
            {
                let ChainModel::Agc(state) = &model;
                budget_tx.send(state.seeds.clone()).expect("the test is waiting");
            }
            Ok(model)
        })
        .expect("a host"),
    );
    let budget = budget_rx.recv().expect("the host's seed budget");
    host.apply_genesis().expect("genesis");
    for block in own {
        host.apply_block_bytes(block.to_bytes().unwrap()).expect("our own block");
    }
    Node { host, factory, budget, _dir: dir }
}

// ---- DW-1314: the competing branch --------------------------------------------------------------------------------------------

const COMMON: u64 = 2;
const OWN_ABOVE_FORK: u64 = 12;
const BRANCH_ABOVE_FORK: u64 = 16;

struct Reorg {
    outcome: Result<AgcSyncOutcome, AgcSyncError>,
    builds: u64,
    events: Vec<SeedEvent>,
    branch_tip: FixedHash,
    tip: (u64, FixedHash),
}

/// A node `OWN_ABOVE_FORK` blocks above the fork on its honest key, offered once a branch of `BRANCH_ABOVE_FORK` blocks on `branch_keys`.
async fn offer_a_heavier_branch(dialled: bool, branch_keys: Vec<String>) -> Reorg {
    let common = chain_on(&[], &vec![honest_key(); COMMON as usize], 10);
    let own = chain_on(&common, &vec![honest_key(); OWN_ABOVE_FORK as usize], 100);
    let branch = chain_on(&common, &branch_keys, 300);
    assert_eq!(branch.len() as u64, COMMON + BRANCH_ABOVE_FORK);
    let branch_tip = branch.last().unwrap().header.hash_for_network(NET);

    let node = node_with(&own);
    if dialled {
        node.host.mark_outbound_peer(PEER.to_vec()).unwrap();
    }
    let before = node.factory.builds().unwrap();
    let outcome = AgcSynchronizer::new(node.host.clone()).sync_with(&MemoryPeer::new(branch)).await;
    let tip = node.host.tip().unwrap().unwrap();
    Reorg {
        outcome,
        builds: node.factory.builds().unwrap() - before,
        events: node.budget.events(),
        branch_tip,
        tip: (tip.height, tip.hash),
    }
}

fn a_key_a_block() -> Vec<String> {
    (0..BRANCH_ABOVE_FORK).map(|i| seed_hex(1_000 + i)).collect()
}

fn assert_adopted(r: &Reorg, who: &str) {
    println!(
        "story-19-4c [adoption/{who}] outcome={:?} builds={} refusals={} tip_height={}",
        r.outcome.as_ref().map(|o| o.reorg_fork_height),
        r.builds,
        count(&r.events, SeedEvent::Refused),
        r.tip.0,
    );
    let outcome = r.outcome.as_ref().expect("one sync call adopts the heavier branch");
    assert_eq!(outcome.reorg_fork_height, Some(COMMON));
    assert_eq!(r.tip, (COMMON + BRANCH_ABOVE_FORK, r.branch_tip), "on the branch");
}

/// ⭐ DW-1314, T1: red before the rule (the sync ended `TryLater` after the credits, the dialled allowance and the bucket).
#[tokio::test]
async fn story_19_4c_a_heavier_fresh_key_branch_from_a_dialled_peer_is_adopted() {
    let r = offer_a_heavier_branch(true, a_key_a_block()).await;
    assert_adopted(&r, "dialled");
    assert_eq!(r.builds, BRANCH_ABOVE_FORK);
    assert_eq!(count(&r.events, SeedEvent::Refused), 0);
}

/// ⭐ DW-1314, T1: the same from a stranger, whose first build alone draws on the strangers' bucket. Red before the rule.
#[tokio::test]
async fn story_19_4c_a_heavier_fresh_key_branch_from_a_stranger_is_adopted() {
    let r = offer_a_heavier_branch(false, a_key_a_block()).await;
    assert_adopted(&r, "stranger");
    assert_eq!(r.builds, BRANCH_ABOVE_FORK);
    assert_eq!(count(&r.events, SeedEvent::Refused), 0);
    assert_eq!(count(&r.events, SeedEvent::SpentStranger), 1);
    assert_eq!(count(&r.events, SeedEvent::SpentCredit) as u64, BRANCH_ABOVE_FORK - 1);
}

/// T3: one build per key and no refusal, in the budget's own record. Keys used twice running: eight keys, eight builds; a header whose key
/// is already cached spends nothing, and at or below the tip it earns nothing either.
#[tokio::test]
async fn story_19_4c_adoption_costs_one_build_per_key_and_no_refusal() {
    let r = offer_a_heavier_branch(true, (0..BRANCH_ABOVE_FORK).map(|i| seed_hex(1_000 + i / 2)).collect()).await;
    assert_adopted(&r, "dialled, keys twice");
    let keys = BRANCH_ABOVE_FORK / 2;
    assert_eq!(r.builds, keys);

    let tip_above_fork = OWN_ABOVE_FORK;
    let mut expected = Vec::new();
    for i in 0..BRANCH_ABOVE_FORK {
        let builds = i % 2 == 0;
        if builds {
            expected.push(if i == 0 { SeedEvent::SpentDialled } else { SeedEvent::SpentCredit });
        }
        let above_tip = i + 1 > tip_above_fork;
        if builds || above_tip {
            // The balance: one credit held after a refund; a header above the tip that built nothing adds a second, to the cap.
            let balance = if builds { u8::from(i > tip_above_fork) + 1 } else { SEED_CREDIT_CAP };
            expected.push(SeedEvent::Earned { balance });
        }
    }
    assert_eq!(r.events, expected);
}

// ---- today's walk, and the bound after the rule: the budget alone, its clock injected -------------------------------------------

/// Seconds until a branch forking `depth` blocks below the tip is walked past the tip, which grows by one block per 60 s; `None` when the
/// fork falls past `MAX_REWIND_DEPTH` first. A new key in each block, the sender holding the most credits it can, retrying at every refill.
/// `refund`: `false` is the earn rule before Story 19.4c (nothing earned at or below the tip), `true` the rule after it.
fn walk(dialled: bool, depth: u64, refund: bool) -> Option<u64> {
    let budget = SeedAdmission::new();
    if dialled {
        budget.mark_outbound(&PEER);
    }
    for _ in 0..SEED_CREDIT_CAP {
        budget.earn(&PEER);
    }
    let start = Instant::now();
    let mut verified = 0u64;
    let mut secs = 0u64;
    loop {
        let behind = depth + secs / 60;
        if behind > MAX_REWIND_DEPTH {
            return None;
        }
        loop {
            budget.begin_command();
            if budget.admit(Some(&PEER), &(verified + 1).to_le_bytes(), start + Duration::from_secs(secs)).is_err() {
                break;
            }
            verified += 1;
            if verified > behind {
                return Some(secs);
            }
            if refund {
                budget.earn(&PEER);
            }
        }
        secs += SEED_REFILL.as_secs();
    }
}

/// T1: the figures of the walk as it was before the rule.
#[test]
fn story_19_4c_pinned_todays_walk_against_a_growing_tip() {
    for (who, dialled) in [("dialled", true), ("stranger", false)] {
        for depth in [100u64, 400] {
            println!(
                "story-19-4c [walk] {who} D={depth}: before={:?} s, after={:?} s (None: never within {MAX_REWIND_DEPTH})",
                walk(dialled, depth, false),
                walk(dialled, depth, true),
            );
        }
    }
    assert_eq!(walk(true, 100, false), Some(17_010), "dialled, D = 100: about 4.7 hours");
    assert_eq!(walk(true, 400, false), None, "dialled, D = 400: never");
    assert_eq!(walk(false, 100, false), None, "a stranger, D = 100: never");
    assert_eq!(walk(false, 400, false), None, "a stranger, D = 400: never");
    for dialled in [true, false] {
        for depth in [100, 400] {
            assert_eq!(walk(dialled, depth, true), Some(0), "with the credit given back the walk waits for nothing");
        }
    }
}

/// The stated bound: with the dialled allowance and the strangers' bucket both spent by others, a dialled peer waits one refill for its first
/// build and none after; a whole `MAX_REWIND_DEPTH` of fresh keys is then admitted at one instant.
#[test]
fn story_19_4c_the_stated_bound_is_one_refill_wait_then_none() {
    let budget = SeedAdmission::new();
    let t0 = Instant::now();
    budget.mark_outbound(b"another-dialled");
    budget.mark_outbound(&PEER);
    for i in 0..SEED_DIALLED_BURST + SEED_BUCKET_BURST {
        budget.begin_command();
        budget.admit(Some(b"another-dialled"), &i.to_le_bytes(), t0).expect("the allowance, then the bucket");
    }
    budget.begin_command();
    assert!(budget.admit(Some(&PEER), b"first", t0).is_err());
    budget.begin_command();
    assert!(budget.admit(Some(&PEER), b"first", t0 + SEED_REFILL - Duration::from_secs(1)).is_err());
    let later = t0 + SEED_REFILL;
    for height in 0..MAX_REWIND_DEPTH {
        budget.begin_command();
        budget.admit(Some(&PEER), &height.to_le_bytes(), later).unwrap_or_else(|e| panic!("build {height} refused: {e:?}"));
        budget.earn(&PEER); // what the state does when that header proves its work
    }
}

/// The bound through the state: others have spent the strangers' bucket, and a sender holding one credit walks a whole branch below the tip,
/// a new key in each block, because each build is given back.
#[test]
fn story_19_4c_with_the_shared_budget_spent_one_credit_walks_a_whole_branch() {
    let own = chain_on(&[], &vec![honest_key(); 6], 100);
    let keys: Vec<String> = (0..5).map(|i| seed_hex(70 + i)).collect();
    let branch = headers_of(&chain_on(&[], &keys, 300));
    let factory = RandomXFactory::new(NODE_VM_SLOTS);
    let s = easy_node(&own, factory.clone());
    for i in 0..SEED_BUCKET_BURST {
        s.seeds.begin_command();
        s.seeds.admit(Some(b"others"), &i.to_le_bytes(), Instant::now()).expect("the burst");
    }
    s.seeds.earn(&PEER);

    s.set_origin(Some(PEER.to_vec()));
    s.check_headers_bytes(0, &branch).expect("five builds on one credit");
    let events = s.seeds.events();
    assert_eq!(factory.builds().unwrap(), 5);
    assert_eq!((count(&events, SeedEvent::SpentCredit), count(&events, SeedEvent::Refused)), (5, 0));
    assert_eq!(s.seeds.credits(&PEER), 1);
}

// ---- what the rule must not reopen --------------------------------------------------------------------------------------------

const TARGET: u64 = 32;
const OWN_BLOCKS: u64 = 3;

fn hard_rules() -> BaseNodeConsensusManager {
    rules_with(|b| {
        b.clear_proof_of_work().add_proof_of_work(ALGO, PowAlgorithmConstants {
            min_difficulty: Difficulty::from_u64(TARGET).unwrap(),
            max_difficulty: Difficulty::from_u64(TARGET).unwrap(),
            target_time: 60,
        })
    })
}

/// A node at difficulty [`TARGET`], `OWN_BLOCKS` blocks high (told they are measured), with a factory of its own.
fn hard_node(factory: RandomXFactory) -> AgcChainState<ModelCheck> {
    let rules = hard_rules();
    let mut s = fresh_state(rules.clone(), factory);
    for height in 1..=OWN_BLOCKS {
        let mut block = build(&mut s, Build::new(Vec::new(), 100 + height));
        block.header.pow =
            monero_pow_for(&rules, block.header.height, block.header.merge_mining_hash_for_network(NET), &honest_key(), None);
        apply_measured(&mut s, &block, TARGET);
    }
    s
}

/// A height-1 header (a sibling below the node's tip) under `seed` whose RandomX hash clears [`TARGET`] (`honest`) or misses it (junk).
fn ground_sibling(seed: &str, honest: bool) -> Vec<u8> {
    let rules = hard_rules();
    let mut twin = fresh_state(rules.clone(), RandomXFactory::new(1));
    let mut block = build(&mut twin, Build::new(Vec::new(), 700));
    let mm_hash = block.header.merge_mining_hash_for_network(NET);
    let aux = twin.aux_chain_id();
    let factory = RandomXFactory::new(1);
    for nonce in 0..2_000u32 {
        block.header.pow = monero_pow_for(&rules, block.header.height, mm_hash, seed, Some(nonce));
        let achieved = monero_randomx_difficulty(&AgcHeaderView::new(&block.header, NET), &factory, &aux, &rules).unwrap();
        if (achieved.as_u64() >= TARGET) == honest {
            return borsh::to_vec(&block.header).unwrap();
        }
    }
    panic!("no nonce found");
}

/// A header below its target earns nothing and burns. With a real stale block first, that block buys the one build the junk then takes.
#[test]
fn story_19_4c_a_header_below_its_target_earns_nothing_and_burns() {
    let stale = ground_sibling(&seed_hex(20), true);
    let junk = ground_sibling(&seed_hex(21), false);
    let factory = RandomXFactory::new(NODE_VM_SLOTS);
    let s = hard_node(factory.clone());

    s.set_origin(Some(PEER.to_vec()));
    s.check_headers_bytes(0, &[stale]).expect("a real sibling below the tip");
    assert_eq!(s.seeds.credits(&PEER), 1, "its build is given back");

    s.set_origin(Some(PEER.to_vec()));
    let e = s.check_headers_bytes(0, &[junk]).expect_err("below the target");
    assert!(format!("{e:?}").contains("AchievedDifficultyTooLow"), "{e:?}");
    assert_eq!(s.seeds.credits(&PEER), 0, "burned");
    assert_eq!(factory.builds().unwrap(), 2);
    assert_eq!(
        s.seeds.events(),
        vec![SeedEvent::SpentStranger, SeedEvent::Earned { balance: 1 }, SeedEvent::SpentCredit, SeedEvent::Burned],
    );
}

/// A node at difficulty one, `own` blocks high on the honest key, with a factory of its own.
fn easy_node(own: &[AgcBlock], factory: RandomXFactory) -> AgcChainState<ModelCheck> {
    let mut s = fresh_state(rules(), factory);
    for block in own {
        apply_measured(&mut s, block, 1);
    }
    s
}

/// A verified header replayed is a cache hit: it builds nothing and earns nothing. Neither does a header at or below the tip whose key is
/// already cached. After a restart the verified set is empty, and the same header is refunded once more.
/// That is one build per mined header per restart only while the verified set holds the whole stock; past its capacity it is not (DW-1907).
#[test]
fn story_19_4c_a_replayed_header_earns_nothing() {
    let own = chain_on(&[], &vec![honest_key(); 4], 100);
    let sibling = headers_of(&chain_on(&[], &[seed_hex(30)], 300));
    let same_key = headers_of(&chain_on(&[], &[seed_hex(30)], 400));
    let factory = RandomXFactory::new(NODE_VM_SLOTS);
    let s = easy_node(&own, factory.clone());

    s.set_origin(Some(PEER.to_vec()));
    s.check_headers_bytes(0, &sibling).expect("a real sibling");
    assert_eq!((factory.builds().unwrap(), s.seeds.credits(&PEER)), (1, 1));
    for replayer in [PEER, [7; 32]] {
        for _ in 0..3 {
            s.set_origin(Some(replayer.to_vec()));
            s.check_headers_bytes(0, &sibling).expect("known");
        }
    }
    assert_eq!((factory.builds().unwrap(), s.seeds.credits(&PEER), s.seeds.credits(&[7; 32])), (1, 1, 0));
    s.set_origin(Some(vec![8; 32]));
    s.check_headers_bytes(0, &same_key).expect("another sibling under the cached key");
    assert_eq!((factory.builds().unwrap(), s.seeds.credits(&[8; 32])), (1, 0), "nothing built, nothing earned");
    assert_eq!(s.seeds.events(), vec![SeedEvent::SpentStranger, SeedEvent::Earned { balance: 1 }]);

    let factory = RandomXFactory::new(NODE_VM_SLOTS);
    let restarted = easy_node(&own, factory.clone());
    for _ in 0..3 {
        restarted.set_origin(Some(PEER.to_vec()));
        restarted.check_headers_bytes(0, &sibling).expect("the same sibling");
    }
    assert_eq!((factory.builds().unwrap(), restarted.seeds.credits(&PEER)), (1, 1));
    assert_eq!(earns(&restarted.seeds.events()), 1);
}

/// Past the rewind bound, or below the rewind floor, nothing is given back. At the bound and at the floor it is.
#[test]
fn story_19_4c_a_branch_past_the_rewind_bound_earns_nothing() {
    const OWN: u64 = 6;
    let own = chain_on(&[], &vec![honest_key(); OWN as usize], 100);
    // Three headers forking at the genesis, a key each: one more than the strangers' bucket holds.
    let branch = headers_of(&chain_on(&[], &[seed_hex(40), seed_hex(41), seed_hex(42)], 300));

    let judge = |max_depth: u64, floor: Option<u64>| {
        let factory = RandomXFactory::new(NODE_VM_SLOTS);
        let mut s = easy_node(&own, factory.clone());
        s.set_max_rewind_depth(max_depth);
        s.hooks.rewind_floor_override = floor;
        s.set_origin(Some(PEER.to_vec()));
        let r = s.check_headers_bytes(0, &branch);
        (r, factory.builds().unwrap(), s.seeds.events())
    };
    let refunded_nothing = |events: &[SeedEvent]| {
        assert_eq!(earns(events), 0, "{events:?}");
        assert_eq!(count(events, SeedEvent::SpentStranger), SEED_BUCKET_BURST as usize);
        assert_eq!(count(events, SeedEvent::Refused), 1);
    };

    for (what, (r, builds, events)) in [("past the bound", judge(OWN - 1, None)), ("below the floor", judge(OWN, Some(1)))] {
        let e = r.expect_err(what);
        assert!(matches!(e, AgcStateError::SeedNotAdmitted { .. }), "{what}: {e:?}");
        assert_eq!(builds, u64::from(SEED_BUCKET_BURST), "{what}");
        refunded_nothing(&events);
    }

    // The fork exactly at the bound, and exactly at the floor (both the genesis).
    let (r, builds, events) = judge(OWN, Some(0));
    r.expect("at the bound and the floor the builds are given back");
    assert_eq!((builds, earns(&events), count(&events, SeedEvent::Refused)), (3, 3, 0));
}

/// Junk below the tip from any number of fresh identities: the builds admitted are the strangers' burst, as before, and nothing is earned.
#[test]
fn story_19_4c_free_identities_with_no_work_get_no_more_builds_than_before() {
    const IDENTITIES: u64 = 8;
    let junk: Vec<Vec<u8>> = (0..IDENTITIES).map(|i| ground_sibling(&seed_hex(50 + i), false)).collect();
    let factory = RandomXFactory::new(NODE_VM_SLOTS);
    let s = hard_node(factory.clone());
    let mut refused = 0;
    for (i, header) in junk.iter().enumerate() {
        s.set_origin(Some(vec![60 + i as u8; 32]));
        let e = s.check_headers_bytes(0, std::slice::from_ref(header)).expect_err("junk");
        if matches!(e, AgcStateError::SeedNotAdmitted { .. }) {
            refused += 1;
        }
    }
    assert_eq!(factory.builds().unwrap(), u64::from(SEED_BUCKET_BURST));
    assert_eq!(refused, IDENTITIES - u64::from(SEED_BUCKET_BURST));
    assert_eq!(earns(&s.seeds.events()), 0);
    assert_eq!(s.seeds.credit_ledger_len(), 0);
}

// ---- DW-1315: a cycle of keys against the five slots ---------------------------------------------------------------------------

const TURNS: u64 = 4;
const HISTORY: u64 = 3;

fn cycle_keys(k: u64) -> Vec<String> {
    (0..k * TURNS).map(|i| seed_hex(2_000 + i % k)).collect()
}

/// Which key is pinned now: `H` the honest one, a number the cycle's key of that index.
fn pinned_name(factory: &RandomXFactory, k: u64) -> String {
    if factory.is_pinned(&key(&honest_key())).unwrap() {
        return "H".into();
    }
    (0..k)
        .find(|i| factory.is_pinned(&key(&seed_hex(2_000 + i))).unwrap())
        .map_or_else(|| "-".into(), |i| i.to_string())
}

/// The builds of each turn when the cycle's blocks are applied one by one on a node holding `history` honest blocks, and the pin after each.
fn applied_cycle(k: u64, history: u64) -> (Vec<u64>, Vec<String>) {
    let honest = if history == 0 { Vec::new() } else { chain_on(&[], &vec![honest_key(); history as usize], 100) };
    let chain = chain_on(&honest, &cycle_keys(k), 300);
    let factory = RandomXFactory::new(NODE_VM_SLOTS);
    let mut s = fresh_state(rules(), factory.clone());
    for block in &chain[..history as usize] {
        s.apply_block(block).expect("honest history");
    }
    let (mut turns, mut pins) = (Vec::new(), Vec::new());
    for turn in chain[history as usize..].chunks(k as usize) {
        let before = factory.builds().unwrap();
        for block in turn {
            s.apply_block(block).expect("a cycle block");
            pins.push(pinned_name(&factory, k));
        }
        turns.push(factory.builds().unwrap() - before);
    }
    (turns, pins)
}

/// The builds of one sync of the whole cycle (headers first) on a node holding `HISTORY` honest blocks, and the pin seen at each build.
async fn synced_cycle(k: u64) -> (u64, Vec<String>) {
    let honest = chain_on(&[], &vec![honest_key(); HISTORY as usize], 100);
    let chain = chain_on(&honest, &cycle_keys(k), 300);
    let blocks = chain.len() as u64;
    let node = node_with(&honest);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (pins, factory) = (seen.clone(), node.factory.clone());
    node.factory.set_build_hook(move |_| pins.lock().unwrap().push(pinned_name(&factory, k)));
    let before = node.factory.builds().unwrap();
    let outcome = AgcSynchronizer::new(node.host.clone()).sync_with(&MemoryPeer::new(chain)).await.expect("an extension syncs");
    assert_eq!(outcome.tip.height, blocks);
    assert_eq!(count(&node.budget.events(), SeedEvent::Refused), 0);
    let seen = seen.lock().unwrap().clone();
    (node.factory.builds().unwrap() - before, seen)
}

/// ⭐ DW-1315, T2: a measurement. Nothing is changed for it. LocalNet turns the seed-age limit off; on TestNet and MainNet each key of a
/// real cycle also expires 8,256 blocks after the chain first saw it.
#[tokio::test]
async fn story_19_4c_a_key_cycle_is_measured() {
    for k in [5u64, 6, 8, 16] {
        let blocks = k * TURNS;
        let (fresh, fresh_pins) = applied_cycle(k, 0);
        let (after_history, history_pins) = applied_cycle(k, HISTORY);
        let (synced, sync_pins) = synced_cycle(k).await;
        for (how, builds, turns) in [
            ("applied, no history", fresh.iter().sum::<u64>(), format!("{fresh:?}")),
            ("applied, after 3 honest blocks", after_history.iter().sum::<u64>(), format!("{after_history:?}")),
            ("synced headers first, after 3 honest blocks", synced, "-".to_string()),
        ] {
            println!(
                "story-19-4c [cycle] keys={k} blocks={blocks} slots={NODE_VM_SLOTS} {how}: builds={builds} per_block={:.2} per_turn={turns}",
                builds as f64 / blocks as f64,
            );
        }
        println!("story-19-4c [cycle] keys={k} pin after each block, no history: {}", fresh_pins.join(" "));
        println!("story-19-4c [cycle] keys={k} pin after each block, after history: {}", history_pins.join(" "));
        println!("story-19-4c [cycle] keys={k} pin at each build of the sync: {}", sync_pins.join(" "));

        // With no history the pin is always the tip's key (every cycle key is tied, the latest wins).
        let tip_key: Vec<String> = (0..blocks).map(|i| (i % k).to_string()).collect();
        assert_eq!(fresh_pins, tip_key);
        // After three honest blocks the honest key holds the pin until a cycle key has three votes too: the third turn.
        let moved = (2 * k) as usize;
        assert!(history_pins[..moved].iter().all(|p| p == "H"), "{history_pins:?}");
        assert_eq!(history_pins[moved..], tip_key[moved..]);
        // Headers first, nothing is applied between them: the pin does not move.
        assert!(sync_pins.iter().all(|p| p == "H"), "{sync_pins:?}");
        assert_eq!(synced, blocks, "four slots beside the pinned key: every header rebuilds");
        if k == NODE_VM_SLOTS as u64 {
            assert_eq!(fresh, vec![k, 0, 0, 0], "five keys fit five slots");
            assert_eq!(after_history, vec![5, 5, 2, 0], "until the pin leaves the honest key");
        } else {
            assert_eq!(fresh, vec![k; TURNS as usize], "one build a block");
            assert_eq!(after_history, vec![k; TURNS as usize], "one build a block");
        }
    }
}
