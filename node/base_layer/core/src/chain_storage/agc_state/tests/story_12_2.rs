// Copyright 2026. The AggoraCoin Project
//
// Story 12.2 (D-213): **proof of work is verified once per header, and a RandomX seed is admitted before its VM is built.**
// Names carry `pow_is_verified_once`, `seed_admission` and `push_slots` so the story's `cargo test` filters find them.
//
// Real RandomX throughout: a VM for a seed costs a 256 MiB cache, so each test keeps its distinct seeds few and gives the state under
// test its OWN factory when it counts builds (`RandomXFactory::builds`).
use std::sync::Arc;

use super::*;
use crate::{
    agc_service::header_gate::{block_passes_header_gate, header_bytes_of},
    base_node::sync::agc_sync::{
        AgcSyncError,
        AgcSyncPeer,
        AgcSynchronizer,
        PushRefusals,
        PushSlots,
        MAX_CONCURRENT_PUSH_CALLS,
    },
    chain_storage::{
        agc_selector::ChainModelHost,
        chain_model_driver::{ChainModelDriver, DriverError},
    },
};

fn state_over(factory: RandomXFactory) -> AgcChainState<ModelCheck> {
    let mut s = AgcChainState::open_with(NET, rules(), Box::new(MemAtomicStore::new()), ModelCheck::default(), factory).expect("open");
    s.apply_genesis().expect("genesis");
    s
}

fn seed_hex(n: u64) -> String {
    format!("{n:064x}")
}

/// A block on `s`'s tip carrying `seed` in its proof of work (re-mined for that seed). Not applied.
fn seeded_block(s: &mut AgcChainState<ModelCheck>, coinbase_seed: u64, seed: &str) -> AgcBlock {
    let mut b = build(s, Build::new(Vec::new(), coinbase_seed));
    b.header.pow = monero_pow_for(&rules(), b.header.height, b.header.merge_mining_hash_for_network(NET), seed, None);
    b
}

/// A chain of blocks, one per seed, applied on `twin` and returned.
fn seeded_chain(twin: &mut AgcChainState<ModelCheck>, seeds: &[String]) -> Vec<AgcBlock> {
    seeds
        .iter()
        .enumerate()
        .map(|(i, seed)| {
            let b = seeded_block(twin, 100 + i as u64, seed);
            twin.apply_block(&b).expect("a valid seeded block");
            b
        })
        .collect()
}

fn headers_of(blocks: &[AgcBlock]) -> Vec<Vec<u8>> {
    blocks.iter().map(|b| borsh::to_vec(&b.header).unwrap()).collect()
}

fn bytes_of(blocks: &[AgcBlock]) -> Vec<Vec<u8>> {
    blocks.iter().map(|b| b.to_bytes().expect("bytes")).collect()
}

fn peer(n: u8) -> Option<Vec<u8>> {
    Some(vec![n; 32])
}

// ---- Task 1: one header, one RandomX hash -------------------------------------------------------------------------------------

/// ⭐ AC 1: a branch of N headers through the sync gate and a winning fork choice, applied, costs exactly N RandomX hashes.
#[test]
fn pow_is_verified_once_a_branch_through_the_gate_fork_choice_and_the_reorg_costs_n_hashes() {
    let mut twin = state_over(RandomXFactory::new(2));
    let blocks = extend(&mut twin, 6, 10);
    let bytes = bytes_of(&blocks);
    let headers = headers_of(&blocks);

    let mut s = state_over(randomx());
    let pow = s.hooks.pow_verifications.get();
    s.check_headers_bytes(0, &headers).expect("the sync gate");
    assert_eq!(s.hooks.pow_verifications.get() - pow, 6, "the gate hashes each header once");
    s.choose_fork_bytes(0, &bytes).expect("fork choice");
    assert_eq!(s.hooks.pow_verifications.get() - pow, 6, "fork choice hashes nothing it has already measured");
    match s.reorg_or_restore_bytes(0, &bytes, &[]).expect("the reorg") {
        ReorgOutcome::Switched(done) => assert_eq!(done.len(), 6),
        other => panic!("{other:?}"),
    }
    assert_eq!(s.tip().unwrap().unwrap().height, 6);
    assert_eq!(s.hooks.pow_verifications.get() - pow, 6, "N headers, exactly N RandomX hashes, at every door together");
    assert_eq!(s.verified_header_count(), 6);
}

/// The push door: the host's gate and the engine's apply of one block cost ONE hash (they cost two).
#[test]
fn pow_is_verified_once_a_pushed_block_costs_one_hash_across_the_host_gate_and_the_apply() {
    let mut twin = state_over(RandomXFactory::new(2));
    let blocks = extend(&mut twin, 3, 10);
    let mut s = state_over(randomx());
    let pow = s.hooks.pow_verifications.get();
    for b in &blocks {
        let bytes = b.to_bytes().unwrap();
        let tip = s.tip().unwrap().unwrap().height;
        assert!(block_passes_header_gate(&s, tip, &bytes), "the host gate");
        s.apply_block_bytes(&bytes).expect("the engine");
    }
    assert_eq!(s.hooks.pow_verifications.get() - pow, 3, "three blocks, three hashes");
}

fn high_difficulty_rules(d: u64) -> BaseNodeConsensusManager {
    rules_with(|b| {
        b.clear_proof_of_work().add_proof_of_work(ALGO, PowAlgorithmConstants {
            min_difficulty: Difficulty::from_u64(d).unwrap(),
            max_difficulty: Difficulty::from_u64(d).unwrap(),
            target_time: 120,
        })
    })
}

/// ⭐ AC 5 (scoping note 1): the set stores the ACHIEVED difficulty, and every door re-compares it with its own branch's target. A header
/// cached at `A` against a branch whose target exceeds `A` is refused `AchievedDifficultyTooLow` WITHOUT a RandomX hash. (LocalNet runs at
/// difficulty one, so the entry is planted and the target raised through the rules.)
#[test]
fn pow_is_verified_once_a_cached_header_is_judged_against_each_branchs_own_target_without_a_hash() {
    let factory = RandomXFactory::new(2);
    let mut twin = state_over(factory.clone());
    let block = extend(&mut twin, 1, 10).remove(0);
    let header = borsh::to_vec(&block.header).unwrap();

    let judge = |target: u64| -> (Result<(), AgcStateError>, u64, u64) {
        let mut s: AgcChainState<ModelCheck> =
            AgcChainState::open_with(NET, high_difficulty_rules(target), Box::new(MemAtomicStore::new()), ModelCheck::default(), factory.clone())
                .unwrap();
        s.apply_genesis().unwrap();
        s.verified.lock().unwrap().insert(block.header.hash_for_network(NET), 5);
        let (pow, builds) = (s.hooks.pow_verifications.get(), factory.builds().unwrap());
        let r = s.check_headers_bytes(0, std::slice::from_ref(&header));
        (r, s.hooks.pow_verifications.get() - pow, factory.builds().unwrap() - builds)
    };
    let (r, hashes, builds) = judge(1_000);
    let e = r.expect_err("recorded at 5, the branch's target is 1,000");
    assert!(format!("{e:?}").contains("AchievedDifficultyTooLow"), "{e:?}");
    assert_eq!((hashes, builds), (0, 0), "refused without a RandomX hash or a VM build");
    let (r, hashes, _) = judge(3);
    r.expect("the same recorded 5 clears an easier branch's target of 3");
    assert_eq!(hashes, 0, "and still no hash");
}

/// An entry is inserted only when the header cleared the target of the branch that measured it: a header that fails its target is not
/// remembered (so a sender cannot fill the set without paying), and is measured again if asked again.
#[test]
fn pow_is_verified_once_only_a_header_that_cleared_its_target_enters_the_set() {
    let factory = RandomXFactory::new(2);
    let mut twin = state_over(factory.clone());
    let block = extend(&mut twin, 1, 10).remove(0);
    let header = borsh::to_vec(&block.header).unwrap();
    let mut s: AgcChainState<ModelCheck> =
        AgcChainState::open_with(NET, high_difficulty_rules(1 << 60), Box::new(MemAtomicStore::new()), ModelCheck::default(), factory)
            .unwrap();
    s.apply_genesis().unwrap();
    let e = s.check_headers_bytes(0, std::slice::from_ref(&header)).expect_err("far below the target");
    assert!(format!("{e:?}").contains("AchievedDifficultyTooLow"), "{e:?}");
    assert_eq!(s.verified_header_count(), 0, "a header that failed its target is not remembered");
    assert_eq!(s.hooks.pow_verifications.get(), 1);
}

// ---- Task 2: the seed budget, the reserved slot, the factory ---------------------------------------------------------------

/// ⭐ AC 2 and 3 (Story 12.16): credit-less senders share ONE node-wide budget of two VM builds, whoever they are; the refusal is a distinct
/// "retry later" that lists nothing; and a peer that has delivered verified work is not starved by the strangers.
#[test]
fn seed_admission_strangers_share_the_node_wide_budget_and_a_refusal_is_not_a_fault_nor_listed() {
    let seeds: Vec<String> = (1..=3).map(seed_hex).collect();
    let mut twin = state_over(RandomXFactory::new(4));
    let blocks = seeded_chain(&mut twin, &seeds);
    let (header_bytes, bytes) = (headers_of(&blocks), bytes_of(&blocks));

    let factory = RandomXFactory::new(5);
    let mut s = state_over(factory.clone());
    let base = factory.builds().unwrap();

    // Two different strangers take the two tokens, and the chain extends.
    s.set_origin(peer(1));
    s.apply_block_bytes(&bytes[0]).expect("the first seed is admitted");
    s.set_origin(peer(2));
    s.apply_block_bytes(&bytes[1]).expect("the second seed is admitted (burst 2, a different id)");
    assert_eq!(factory.builds().unwrap() - base, 2);
    assert_eq!(s.tip().unwrap().unwrap().height, 2);

    // A third stranger is not admitted NOW: by name, listed nowhere, nothing built.
    s.set_origin(peer(3));
    let e = s.apply_block_bytes(&bytes[2]).expect_err("budget spent");
    assert!(matches!(e, AgcStateError::SeedNotAdmitted { .. }), "{e:?}");
    assert!(!e.is_the_blocks_fault() && !e.is_this_nodes_fault(), "retry later: neither the block's fault nor the node's");
    assert_eq!(s.bad_blocks().len(), 0, "not written to the bad-block list");
    assert_eq!(factory.builds().unwrap() - base, 2, "no VM was built for the refused seed");
    assert_eq!(s.tip().unwrap().unwrap().height, 2, "nothing was applied");
    // The header gate says the same for the sync, and costs the budget once.
    s.set_origin(peer(3));
    let e = s.check_headers_bytes(2, &header_bytes[2..]).expect_err("refused again");
    assert!(matches!(e, AgcStateError::SeedNotAdmitted { .. }), "{e:?}");

    // Peer 1 delivered a verified header above the tip, so it holds a credit: it is not starved by the strangers.
    s.set_origin(peer(1));
    s.apply_block_bytes(&bytes[2]).expect("a peer that delivered work is admitted");
    assert_eq!(s.tip().unwrap().unwrap().height, 3);
    assert_eq!(factory.builds().unwrap() - base, 3);
}

/// One pushed block is judged by the host gate AND the engine: the budget charges it once (the refusal is remembered within a command).
#[test]
fn seed_admission_a_refused_push_costs_one_token_though_the_gate_and_the_engine_both_judge_it() {
    let seeds: Vec<String> = (1..=4).map(seed_hex).collect();
    let mut twin = state_over(RandomXFactory::new(4));
    let blocks = seeded_chain(&mut twin, &seeds);
    let bytes = bytes_of(&blocks);
    let mut s = state_over(RandomXFactory::new(5));
    s.set_origin(peer(1));
    s.apply_block_bytes(&bytes[0]).unwrap();
    // Block 2 is judged by the host gate and then the engine: the gate spends the node-wide bucket's second (last) token, the engine finds the header measured.
    s.set_origin(peer(2));
    assert!(block_passes_header_gate(&s, 1, &bytes[1]), "the gate spends the second token and passes");
    s.apply_block_bytes(&bytes[1]).expect("the engine finds the header measured: no second token");
    // Out of tokens now: the gate refuses block 3 and the engine's own refusal in the same command is the memo, one charge.
    s.set_origin(peer(3));
    assert!(!block_passes_header_gate(&s, 2, &bytes[2]));
    let e = s.apply_block_bytes(&bytes[2]).expect_err("still refused");
    assert!(matches!(e, AgcStateError::SeedNotAdmitted { .. }), "{e:?}");
    // The node's own work (no sender) is never charged to a peer's bucket, so the block the peer was refused is applied.
    s.set_origin(None);
    s.apply_block_bytes(&bytes[2]).expect("this node's own work is not charged to a peer");
    assert_eq!(s.tip().unwrap().unwrap().height, 3);
}

/// ⭐ AC 2: the tip's seed holds a reserved slot the factory never evicts: a stream of other peers' unseen seeds cannot push the honest
/// seed's VM out. A factory of two slots, the tip's seed pinned, three strangers' seeds through it.
#[test]
fn seed_admission_the_tip_seed_vm_survives_a_stream_of_unseen_seeds() {
    let honest = seed_hex(1);
    let strangers: Vec<String> = (10..13).map(seed_hex).collect();
    let mut twin = state_over(RandomXFactory::new(4));
    let first = seeded_block(&mut twin, 100, &honest);
    twin.apply_block(&first).unwrap();
    // Three competing second blocks, each with its own never-seen seed.
    let rivals: Vec<AgcBlock> = strangers.iter().enumerate().map(|(i, seed)| seeded_block(&mut twin, 200 + i as u64, seed)).collect();

    let factory = RandomXFactory::new(2);
    let mut s = state_over(factory.clone());
    s.apply_block(&first).expect("the honest block");
    let key = hex::decode(&honest).unwrap();
    assert!(factory.contains(&key).unwrap(), "the honest seed's VM is built");
    let before = factory.builds().unwrap();
    for r in &rivals {
        s.set_origin(None);
        // Each stranger's header is judged and builds its VM (no sender: this node's own check is not charged to a peer's bucket).
        s.check_headers_bytes(1, &[borsh::to_vec(&r.header).unwrap()]).expect("a valid header on the tip");
    }
    assert_eq!(factory.builds().unwrap() - before, 3, "three unseen seeds, three builds");
    assert!(factory.contains(&key).unwrap(), "the tip's seed VM survived every stranger");
    assert_eq!(factory.get_count().unwrap(), 2, "the factory stayed within its two slots");
}

/// ⭐ AC 4: the verifier's factory has the configured number of slots, and what the status reads is that factory (a clone shares it).
#[test]
fn seed_admission_the_verifiers_factory_has_the_configured_slots_and_the_status_reads_it() {
    let configured = RandomXFactory::new(5);
    let status_view = configured.clone();
    let mut twin = state_over(RandomXFactory::new(4));
    let blocks = seeded_chain(&mut twin, &(1..=3).map(seed_hex).collect::<Vec<_>>());
    let mut s = state_over(configured);
    assert_eq!(s.randomx_factory().max_vms().unwrap(), 5, "not the default two");
    for b in &blocks {
        s.apply_block(b).unwrap();
    }
    assert_eq!(status_view.get_count().unwrap(), 3, "three seeds are three VMs: more than a default factory of two could hold");
    assert_eq!(s.randomx_factory().get_count().unwrap(), 3, "the status's factory IS the verifier's");
}

/// `SeedNotAdmitted` is a refusal of the caller's request, not this node's failure, and not a refusal of the block.
#[test]
fn seed_admission_is_classified_retry_later() {
    let e = AgcStateError::SeedNotAdmitted { reason: "x" };
    assert_eq!(e.disposition(), Disposition::RefusesCaller);
    assert!(!e.is_the_blocks_fault());
    assert!(!e.is_this_nodes_fault(), "a server must not answer it `internal`");
}

// ---- the sync: retry later, never a fault ----------------------------------------------------------------------------------

/// A driver over a real host whose header gate is out of seed budget.
struct OutOfBudget {
    inner: Arc<ChainModelHost>,
    asked_for: std::sync::Mutex<Vec<Option<Vec<u8>>>>,
    /// Story 12.16: a REAL refusal (made by a real state) to answer with, once, instead of the seed refusal.
    refusal: std::sync::Mutex<Option<AgcStateError>>,
}

impl ChainModelDriver for OutOfBudget {
    fn tip(&self) -> Result<Option<crate::chain_storage::chain_model_driver::DrivenTip>, DriverError> {
        self.inner.tip()
    }
    fn apply_genesis(&self) -> Result<crate::chain_storage::chain_model_driver::DrivenBlock, DriverError> {
        ChainModelDriver::apply_genesis(self.inner.as_ref())
    }
    fn apply_block_bytes(&self, bytes: Vec<u8>) -> Result<crate::chain_storage::chain_model_driver::DrivenBlock, DriverError> {
        self.inner.apply_block_bytes(bytes)
    }
    fn choose_fork_bytes(&self, f: u64, b: Vec<Vec<u8>>) -> Result<crate::chain_storage::chain_model_driver::DrivenForkChoice, DriverError> {
        self.inner.choose_fork_bytes(f, b)
    }
    fn reorg_or_restore_bytes(&self, f: u64, n: Vec<Vec<u8>>, o: Vec<Vec<u8>>) -> Result<crate::chain_storage::chain_model_driver::DrivenReorg, DriverError> {
        self.inner.reorg_or_restore_bytes(f, n, o)
    }
    fn build_template(&self, c: Vec<u8>, h: usize) -> Result<crate::chain_storage::chain_model_driver::DrivenTemplate, DriverError> {
        self.inner.build_template(c, h)
    }
    fn health(&self) -> Result<crate::chain_storage::chain_model_driver::DriverHealth, DriverError> {
        ChainModelDriver::health(self.inner.as_ref())
    }
    fn hash_at(&self, height: u64) -> Result<Option<FixedHash>, DriverError> {
        self.inner.hash_at(height)
    }
    fn check_headers_bytes_from(&self, _f: u64, _h: Vec<Vec<u8>>, from_peer: Option<Vec<u8>>) -> Result<(), DriverError> {
        self.asked_for.lock().unwrap().push(from_peer);
        let e = self.refusal.lock().unwrap().take().unwrap_or(AgcStateError::SeedNotAdmitted { reason: "the sender's new-seed budget is spent" });
        Err(DriverError::Model(Box::new(e)))
    }
}

/// A peer that serves a real chain and names itself.
struct NamedPeer {
    inner: super::story_2_6j::ServicePeer,
    id: Vec<u8>,
}

#[async_trait::async_trait]
impl AgcSyncPeer for NamedPeer {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        self.inner.tip().await
    }
    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        self.inner.find_split(points).await
    }
    async fn headers(&self, s: u64, c: u64) -> Result<Vec<crate::proto::core::AgcBlockHeader>, AgcSyncError> {
        self.inner.headers(s, c).await
    }
    async fn blocks(&self, s: u64, c: u64) -> Result<Vec<crate::proto::core::AgcBlock>, AgcSyncError> {
        self.inner.blocks(s, c).await
    }
    fn origin(&self) -> Option<Vec<u8>> {
        Some(self.id.clone())
    }
}

/// ⭐ AC 6: a sync whose header gate is told `SeedNotAdmitted` retries: the sender is identified to the gate, the sync says
/// `TryLater`, never `PeerFault`, and nothing is applied or listed.
#[tokio::test]
async fn seed_admission_the_sync_treats_a_refused_seed_as_try_again_not_a_peer_fault() {
    let (a_dir, b_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = Arc::new(ChainModelHost::start(NET, rules(), a_dir.path(), LMDBConfig::default(), RandomXFactory::default()).unwrap());
    a.apply_genesis().unwrap();
    let mut twin = state_over(randomx());
    let blocks = extend(&mut twin, 2, 10);
    for b in &blocks {
        a.apply_block_bytes(b.to_bytes().unwrap()).unwrap();
    }
    let b = Arc::new(ChainModelHost::start(NET, rules(), b_dir.path(), LMDBConfig::default(), RandomXFactory::default()).unwrap());
    b.apply_genesis().unwrap();
    let driver = Arc::new(OutOfBudget { inner: b.clone(), asked_for: Default::default(), refusal: Default::default() });
    let peer = NamedPeer { inner: super::story_2_6j::ServicePeer::new(&a), id: vec![9; 32] };
    let err = AgcSynchronizer::new(driver.clone()).sync_with(&peer).await.expect_err("the gate would not admit the seed");
    assert!(matches!(err, AgcSyncError::TryLater(_)), "retry later, not a fault: {err:?}");
    assert_eq!(driver.asked_for.lock().unwrap().as_slice(), &[Some(vec![9u8; 32])], "the gate was told whose headers they were");
    assert_eq!(b.tip().unwrap().unwrap().height, 0, "nothing was applied");
}

// ---- Story 12.16: a new seed is paid for by work ---------------------------------------------------------------------------

/// A header that fails the cheap merge-mining check spends no token and no credit, and builds no VM, however many ids send it.
#[test]
fn no_seed_token_is_spent_before_verify_header_passes() {
    let seed = seed_hex(1);
    let mut twin = state_over(RandomXFactory::new(4));
    let good = seeded_block(&mut twin, 100, &seed);
    // The header's own field changes after the proof of work was made for it: the merge-mining hash is no longer in the coinbase.
    let mut broken = good.clone();
    broken.header.timestamp = EpochTime::from(broken.header.timestamp.as_u64() + 1);
    let broken_header = borsh::to_vec(&broken.header).unwrap();

    let factory = RandomXFactory::new(3);
    let s = state_over(factory.clone());
    let base = factory.builds().unwrap();
    s.seeds.earn(&[1; 32]);
    let pow = s.hooks.pow_verifications.get();
    for id in 0..50u8 {
        s.set_origin(peer(id));
        let e = s.check_headers_bytes(0, &[broken_header.clone()]).expect_err("fails verify_header");
        assert!(!matches!(e, AgcStateError::SeedNotAdmitted { .. }), "refused for the header, not the budget: {e:?}");
    }
    assert_eq!(factory.builds().unwrap() - base, 0, "no VM was built");
    assert_eq!(s.hooks.pow_verifications.get() - pow, 0, "no RandomX hash was taken");
    assert_eq!(s.seeds.credits(&[1; 32]), 1, "the credit holder lost nothing");
    // The stranger bucket is whole: two honest strangers still get their two builds.
    let honest = borsh::to_vec(&good.header).unwrap();
    s.set_origin(peer(60));
    s.check_headers_bytes(0, &[honest]).expect("a valid header with a new seed is admitted, so the bucket was not spent");
    assert_eq!(s.seeds.credits(&[60; 32]), 1, "and the valid header earned its sender a credit");
    assert_eq!(factory.builds().unwrap() - base, 1);
}

/// A replayed verified header earns one credit, not one per replay (a cache hit earns nothing); the credit cap is two.
#[test]
fn seed_admission_a_credit_is_earned_once_per_verified_header() {
    let mut twin = state_over(RandomXFactory::new(2));
    let headers = headers_of(&extend(&mut twin, 3, 10));
    let s = state_over(randomx());
    s.set_origin(peer(1));
    s.check_headers_bytes(0, &headers[..1]).unwrap();
    for _ in 0..5 {
        s.set_origin(peer(1));
        s.check_headers_bytes(0, &headers[..1]).unwrap();
    }
    assert_eq!(s.seeds.credits(&[1; 32]), 1, "one header, one credit, however often it is replayed");
    s.set_origin(peer(1));
    s.check_headers_bytes(0, &headers).unwrap();
    assert_eq!(s.seeds.credits(&[1; 32]), 2, "two more headers, capped at two");
    // The node's own work earns nothing, and creates no ledger entry.
    let before = s.seeds.credits(&[9; 32]);
    s.set_origin(None);
    s.check_headers_bytes(0, &headers).unwrap();
    assert_eq!(s.seeds.credits(&[9; 32]), before);
}

/// A first-time verified header at or below the tip earns nothing: a credit means "delivered new work above our tip".
/// Since Story 19.4c that is so only when no build was charged for it (here the key is already cached): a charged build is given back.
#[test]
fn seed_admission_a_header_at_or_below_the_tip_earns_no_credit() {
    let mut twin = state_over(RandomXFactory::new(2));
    let main = extend(&mut twin, 2, 10);
    let mut fork_twin = state_over(RandomXFactory::new(2));
    let fork = extend(&mut fork_twin, 1, 77);
    let mut s = state_over(randomx());
    s.set_origin(None);
    for b in &main {
        s.apply_block(b).unwrap();
    }
    s.set_origin(peer(4));
    s.check_headers_bytes(0, &headers_of(&fork)).expect("a valid sibling header at height 1");
    assert_eq!(s.seeds.credits(&[4; 32]), 0, "height 1 is at or below the tip (2): no credit");
}

/// ⭐ A failed build burns the credit, and the bad proof of work bans the id on the SYNC path too (it was pardoned before 12.14).
#[tokio::test]
async fn a_sync_peer_whose_vm_build_ends_in_bad_pow_is_banned() {
    use crate::agc_service::ban_policy::FaultClass;
    let hard = high_difficulty_rules(32);
    let factory = RandomXFactory::new(3);
    let mut s = AgcChainState::open_with(NET, hard.clone(), Box::new(MemAtomicStore::new()), ModelCheck::default(), factory.clone()).unwrap();
    s.apply_genesis().unwrap();
    let mut block = build(&mut s, Build::new(Vec::new(), 10));
    // A proof of work for a never-seen seed whose hash misses the target (about 31 nonces in 32 do).
    let seed = seed_hex(7);
    let mm_hash = block.header.merge_mining_hash_for_network(NET);
    let mut found = false;
    for nonce in 0..2_000u32 {
        block.header.pow = monero_pow_for(&hard, block.header.height, mm_hash, &seed, Some(nonce));
        let achieved = monero_randomx_difficulty(&AgcHeaderView::new(&block.header, NET), &RandomXFactory::new(1), &s.aux_chain_id(), &hard).unwrap();
        if achieved.as_u64() < 32 {
            found = true;
            break;
        }
    }
    assert!(found, "a nonce missing the target");
    let peer_id = vec![5u8; 32];
    s.seeds.earn(&peer_id);
    s.seeds.earn(&peer_id);
    let builds = factory.builds().unwrap();
    s.set_origin(Some(peer_id.clone()));
    let err = s.check_headers_bytes(0, &[borsh::to_vec(&block.header).unwrap()]).expect_err("below the target");
    assert!(format!("{err:?}").contains("AchievedDifficultyTooLow"), "{err:?}");
    // Two credits were held; the build spent one and the failure burned the other.
    assert_eq!(s.seeds.credits(&peer_id), 0, "the failed build burned the credit");
    assert_eq!(factory.builds().unwrap() - builds, 1, "the build was admitted");
    assert_eq!(s.verified_header_count(), 0);

    // The same real refusal, through the real synchronizer: the peer's fault, in the ban class.
    let (a_dir, b_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = Arc::new(ChainModelHost::start(NET, rules(), a_dir.path(), LMDBConfig::default(), RandomXFactory::default()).unwrap());
    a.apply_genesis().unwrap();
    let mut twin = state_over(randomx());
    for b in &extend(&mut twin, 2, 10) {
        a.apply_block_bytes(b.to_bytes().unwrap()).unwrap();
    }
    let b = Arc::new(ChainModelHost::start(NET, rules(), b_dir.path(), LMDBConfig::default(), RandomXFactory::default()).unwrap());
    b.apply_genesis().unwrap();
    let driver = Arc::new(OutOfBudget { inner: b.clone(), asked_for: Default::default(), refusal: std::sync::Mutex::new(Some(err)) });
    let peer = NamedPeer { inner: super::story_2_6j::ServicePeer::new(&a), id: peer_id };
    let e = AgcSynchronizer::new(driver).sync_with(&peer).await.expect_err("bad proof of work");
    assert!(matches!(e, AgcSyncError::BadProofOfWork(_)), "{e:?}");
    let class = FaultClass::of_sync_error(&e).expect("a fault");
    assert_eq!(class, FaultClass::BadProofOfWork);
    assert!(class.term().is_some(), "and that class bans");
}

// ---- Task 3: push slots per peer, and a refusal recorded against its sender ------------------------------------------------

/// The service's slots: one peer cannot hold the node-wide ceiling.
#[test]
fn push_slots_the_service_gives_a_peer_one_slot_of_the_ceiling_and_frees_it_with_the_call() {
    let slots: Arc<PushSlots> = Default::default();
    let a = slots.try_acquire(b"a").expect("a");
    assert!(slots.try_acquire(b"a").is_none(), "one peer cannot hold every slot");
    assert!(slots.try_acquire(b"b").is_some(), "another peer still can");
    assert_eq!(MAX_CONCURRENT_PUSH_CALLS, 2);
    drop(a);
}

/// ⭐ A refused push is recorded against its sender through the REAL service handler, and a seed refusal is recorded under its own count.
#[tokio::test]
async fn push_slots_a_refused_push_is_recorded_against_its_sender_and_a_good_one_is_not() {
    use crate::{base_node::sync::agc_sync::AgcSyncRpcService, proto::base_node::AgcPushBlockRequest};
    let dir = tempfile::tempdir().unwrap();
    let h = Arc::new(ChainModelHost::start(NET, rules(), dir.path(), LMDBConfig::default(), RandomXFactory::default()).unwrap());
    h.apply_genesis().unwrap();
    let mut twin = state_over(randomx());
    let good = extend(&mut twin, 1, 10);
    // A block on the tip whose header has a proof of work for another header: refused by the engine.
    let bad = build(&mut twin, Build { pow_for_other: true, ..Build::new(Vec::new(), 20) });
    let service = AgcSyncRpcService::new(Some(h.clone() as Arc<dyn ChainModelDriver>)).with_network(NET);
    let ledger: Arc<PushRefusals> = service.push_refusals();
    let refused = service.push_block(vec![1; 32], AgcPushBlockRequest { block: bad.to_bytes().unwrap() }).await.unwrap().into_message();
    // `bad` builds on block 1, which this node does not have yet: first take the good one from another peer.
    assert_eq!(refused.outcome, crate::agc_service::item_relay::PUSH_NEEDS_SYNC, "not on our tip: a sync, nothing recorded");
    assert!(ledger.of(&[1; 32]).is_none());
    let ok = service.push_block(vec![2; 32], AgcPushBlockRequest { block: good[0].to_bytes().unwrap() }).await.unwrap().into_message();
    assert_eq!(ok.outcome, crate::agc_service::item_relay::PUSH_ADDED);
    assert!(ledger.of(&[2; 32]).is_none(), "a good push records nothing");
    // Now `bad` is on our tip and its proof of work is not its own.
    let refused = service.push_block(vec![1; 32], AgcPushBlockRequest { block: bad.to_bytes().unwrap() }).await.unwrap().into_message();
    assert_eq!(refused.outcome, crate::agc_service::item_relay::PUSH_REFUSED);
    let r = ledger.of(&[1; 32]).expect("recorded against the sender");
    // Story 12.4: the proof-of-work refusal has its own count (it is the one refusal that bans).
    assert_eq!((r.refused, r.bad_proof_of_work, r.seed_not_admitted), (0, 1, 0));
    assert!(ledger.of(&[2; 32]).is_none(), "and against nobody else");
}

/// A push whose seed the node will not build a VM for yet is answered "needs a sync" (retry), is recorded under its OWN count (so Story
/// 12.4 does not ban on it), and a credit-holding sender's push of the same block is admitted.
#[tokio::test]
async fn push_slots_a_seed_refusal_is_recorded_apart_from_a_verdict_and_answered_retry_later() {
    use crate::{base_node::sync::agc_sync::AgcSyncRpcService, proto::base_node::AgcPushBlockRequest};
    let seeds: Vec<String> = (1..=3).map(seed_hex).collect();
    let mut twin = state_over(RandomXFactory::new(4));
    let blocks = seeded_chain(&mut twin, &seeds);
    let dir = tempfile::tempdir().unwrap();
    let h = Arc::new(ChainModelHost::start(NET, rules(), dir.path(), LMDBConfig::default(), RandomXFactory::new(5)).unwrap());
    h.apply_genesis().unwrap();
    let service = AgcSyncRpcService::new(Some(h.clone() as Arc<dyn ChainModelDriver>)).with_network(NET);
    let ledger: Arc<PushRefusals> = service.push_refusals();
    for (i, b) in blocks[..2].iter().enumerate() {
        let r = service.push_block(vec![1 + i as u8; 32], AgcPushBlockRequest { block: b.to_bytes().unwrap() }).await.unwrap().into_message();
        assert_eq!(r.outcome, crate::agc_service::item_relay::PUSH_ADDED);
    }
    let third = AgcPushBlockRequest { block: blocks[2].to_bytes().unwrap() };
    let r = service.push_block(vec![3; 32], third.clone()).await.unwrap().into_message();
    assert_eq!(r.outcome, crate::agc_service::item_relay::PUSH_NEEDS_SYNC, "retry later, never PUSH_REFUSED: {}", r.reason);
    let rec = ledger.of(&[3; 32]).expect("recorded");
    assert_eq!((rec.refused, rec.seed_not_admitted), (0, 1), "under its own count");
    let r = service.push_block(vec![1; 32], third).await.unwrap().into_message();
    assert_eq!(r.outcome, crate::agc_service::item_relay::PUSH_ADDED, "a sender that delivered work (it holds a credit) is not starved");
}

// ---- review patch: the pin follows the tip, the sender reaches the gate, the slots are per peer, the sync retries ---------------

/// The reserved slot names the TIP's seed after a rewind, not the seed of the block that was undone. Honest seed A at height 1, B at height
/// 2 (pinned); rewind to 1 re-pins A; then two strangers' seeds through a two-slot factory evict B and each other, never A.
#[test]
fn seed_admission_the_pin_follows_the_tip_after_a_rewind() {
    let (a, b) = (seed_hex(1), seed_hex(2));
    let mut twin = state_over(RandomXFactory::new(4));
    let blocks = seeded_chain(&mut twin, &[a.clone(), b.clone()]);
    // Rivals for height 2 on top of block 1, each with a never-seen seed.
    let mut twin2 = state_over(RandomXFactory::new(4));
    twin2.apply_block(&blocks[0]).unwrap();
    let rivals: Vec<AgcBlock> = (20..22u64).map(|i| seeded_block(&mut twin2, 300 + i, &seed_hex(i))).collect();

    let factory = RandomXFactory::new(2);
    let mut s = state_over(factory.clone());
    s.apply_block(&blocks[0]).unwrap();
    s.apply_block(&blocks[1]).unwrap();
    s.rewind_to(1).unwrap();
    let key_a = hex::decode(&a).unwrap();
    assert!(factory.contains(&key_a).unwrap());
    for r in &rivals {
        s.set_origin(None);
        s.check_headers_bytes(1, &[borsh::to_vec(&r.header).unwrap()]).expect("a valid header on the tip");
    }
    assert!(factory.contains(&key_a).unwrap(), "the new tip's seed VM survived, so the pin moved with the rewind");
    assert!(!factory.contains(&hex::decode(&b).unwrap()).unwrap(), "the undone block's seed was not protected");
}

/// A host driver asked on behalf of one sender: its budget runs out (`SeedNotAdmitted` through the driver), another sender is admitted.
#[test]
fn seed_admission_the_host_charges_the_sender_of_a_header_check_to_its_credit_else_the_node_wide_budget() {
    let seeds: Vec<String> = (1..=3).map(seed_hex).collect();
    let mut twin = state_over(RandomXFactory::new(4));
    let headers = headers_of(&seeded_chain(&mut twin, &seeds));
    let dir = tempfile::tempdir().unwrap();
    let h = ChainModelHost::start(NET, rules(), dir.path(), LMDBConfig::default(), RandomXFactory::new(5)).unwrap();
    h.apply_genesis().unwrap();
    h.check_headers_bytes_from(0, headers[..1].to_vec(), peer(1)).expect("first unseen seed");
    h.check_headers_bytes_from(0, headers[..2].to_vec(), peer(2)).expect("second (burst 2, another id); the first is already measured");
    let e = h.check_headers_bytes_from(0, headers.clone(), peer(3)).expect_err("the third unseen seed, a third stranger");
    assert!(AgcStateError::is_seed_not_admitted_in(&e), "{e:?}");
    h.check_headers_bytes_from(0, headers.clone(), peer(1)).expect("a sender that delivered a verified header holds a credit");
}

/// The service holds a slot for peer A (as a call in flight would): A's push is told to sync, B's is served.
#[tokio::test]
async fn push_slots_a_peer_holding_its_slot_is_told_to_sync_while_another_is_served() {
    use crate::{base_node::sync::agc_sync::AgcSyncRpcService, proto::base_node::AgcPushBlockRequest};
    let mut twin = state_over(randomx());
    let good = extend(&mut twin, 1, 10);
    let dir = tempfile::tempdir().unwrap();
    let h = Arc::new(ChainModelHost::start(NET, rules(), dir.path(), LMDBConfig::default(), RandomXFactory::default()).unwrap());
    h.apply_genesis().unwrap();
    let service = AgcSyncRpcService::new(Some(h.clone() as Arc<dyn ChainModelDriver>)).with_network(NET);
    let slots = service.push_slots();
    let _held = slots.try_acquire(&[1; 32]).expect("peer A's call in flight");
    let req = AgcPushBlockRequest { block: good[0].to_bytes().unwrap() };
    let a = service.push_block(vec![1; 32], req.clone()).await.unwrap().into_message();
    assert_eq!(a.outcome, crate::agc_service::item_relay::PUSH_NEEDS_SYNC, "A already holds its slot: {}", a.reason);
    assert_eq!(h.tip().unwrap().unwrap().height, 0, "A's block was not taken");
    let b = service.push_block(vec![2; 32], req).await.unwrap().into_message();
    assert_eq!(b.outcome, crate::agc_service::item_relay::PUSH_ADDED, "B is served");
}

/// ⭐ The poll's peer, built the way `agc_peer_sync::poll_one` builds it (`RpcAgcSyncPeer::for_node`), names the node it talks to, so
/// the gate charges the right budget. Over a real in-memory RPC connection to the real service.
#[tokio::test]
async fn seed_admission_the_polls_rpc_peer_reports_the_origin_it_was_built_with() {
    use tari_comms::{
        peer_manager::PeerFeatures,
        protocol::rpc::{mock::MockRpcServer, NamedProtocolService},
        test_utils::node_identity::build_node_identity,
    };

    use crate::base_node::sync::agc_sync::{AgcSyncClient, AgcSyncServer, RpcAgcSyncPeer};
    let server_identity = build_node_identity(PeerFeatures::COMMUNICATION_NODE);
    let client_identity = build_node_identity(PeerFeatures::COMMUNICATION_NODE);
    let server = AgcSyncServer::new(crate::base_node::sync::agc_sync::AgcSyncRpcService::new(None));
    let protocol_name = server.as_protocol_name();
    let mut mock = MockRpcServer::new(server, server_identity);
    mock.serve();
    let mut connection = mock.create_connection(client_identity.to_peer(), protocol_name.into()).await;
    let client = connection.connect_rpc_using_builder(AgcSyncClient::builder()).await.expect("a client");
    let peer = RpcAgcSyncPeer::for_node(client, client_identity.node_id());
    assert_eq!(peer.origin(), Some(tari_utilities::ByteArray::to_vec(client_identity.node_id())));
}

/// A driver whose fork choice and reorg both answer `SeedNotAdmitted`, over a real host.
struct ForkSeedRefusing {
    inner: Arc<ChainModelHost>,
    reorg_instead: bool,
}

fn seed_refusal() -> DriverError {
    DriverError::Model(Box::new(AgcStateError::SeedNotAdmitted { reason: "the sender's new-seed budget is spent" }))
}

impl ChainModelDriver for ForkSeedRefusing {
    fn tip(&self) -> Result<Option<crate::chain_storage::chain_model_driver::DrivenTip>, DriverError> {
        self.inner.tip()
    }
    fn apply_genesis(&self) -> Result<crate::chain_storage::chain_model_driver::DrivenBlock, DriverError> {
        ChainModelDriver::apply_genesis(self.inner.as_ref())
    }
    fn apply_block_bytes(&self, bytes: Vec<u8>) -> Result<crate::chain_storage::chain_model_driver::DrivenBlock, DriverError> {
        self.inner.apply_block_bytes(bytes)
    }
    fn choose_fork_bytes(&self, f: u64, b: Vec<Vec<u8>>) -> Result<crate::chain_storage::chain_model_driver::DrivenForkChoice, DriverError> {
        if self.reorg_instead { self.inner.choose_fork_bytes(f, b) } else { Err(seed_refusal()) }
    }
    fn reorg_or_restore_bytes(&self, _f: u64, _n: Vec<Vec<u8>>, _o: Vec<Vec<u8>>) -> Result<crate::chain_storage::chain_model_driver::DrivenReorg, DriverError> {
        Err(seed_refusal())
    }
    fn build_template(&self, c: Vec<u8>, h: usize) -> Result<crate::chain_storage::chain_model_driver::DrivenTemplate, DriverError> {
        self.inner.build_template(c, h)
    }
    fn health(&self) -> Result<crate::chain_storage::chain_model_driver::DriverHealth, DriverError> {
        ChainModelDriver::health(self.inner.as_ref())
    }
    fn hash_at(&self, height: u64) -> Result<Option<FixedHash>, DriverError> {
        self.inner.hash_at(height)
    }
    fn block_bytes_at(&self, height: u64) -> Result<Option<Vec<u8>>, DriverError> {
        self.inner.block_bytes_at(height)
    }
    fn check_headers_bytes(&self, f: u64, h: Vec<Vec<u8>>) -> Result<(), DriverError> {
        self.inner.check_headers_bytes(f, h)
    }
}

/// ⭐ A seed budget met at fork choice or inside the reorg is "retry later" for the sync: `TryLater`, never `PeerFault`.
#[tokio::test]
async fn seed_admission_a_refusal_at_fork_choice_or_the_reorg_is_try_later_not_a_peer_fault() {
    for reorg_instead in [false, true] {
        let (a_dir, b_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let a = Arc::new(ChainModelHost::start(NET, rules(), a_dir.path(), LMDBConfig::default(), RandomXFactory::default()).unwrap());
        a.apply_genesis().unwrap();
        let mut theirs = state_over(randomx());
        for blk in extend(&mut theirs, 3, 10) {
            a.apply_block_bytes(blk.to_bytes().unwrap()).unwrap();
        }
        // This node holds a different, shorter chain: the peer's is a fork heavier than ours, so fork choice and the reorg run.
        let b = Arc::new(ChainModelHost::start(NET, rules(), b_dir.path(), LMDBConfig::default(), RandomXFactory::default()).unwrap());
        b.apply_genesis().unwrap();
        let mut ours = state_over(randomx());
        b.apply_block_bytes(extend(&mut ours, 1, 90).remove(0).to_bytes().unwrap()).unwrap();
        let driver = Arc::new(ForkSeedRefusing { inner: b.clone(), reorg_instead });
        let peer = super::story_2_6j::ServicePeer::new(&a);
        let err = AgcSynchronizer::new(driver).sync_with(&peer).await.expect_err("the engine would not admit the seed");
        assert!(matches!(err, AgcSyncError::TryLater(_)), "reorg_instead={reorg_instead}: {err:?}");
        assert_eq!(b.tip().unwrap().unwrap().height, 1, "nothing was taken");
    }
}

/// ⭐ Story 12.18, AC 3: ONE push, ONE token. The host's whole decision (the gate, then the engine, as `apply_after_gate` runs it) for a block
/// with a never-seen seed spends one token of the node-wide budget (burst 2): a second stranger's push still finds a token, and a third is refused.
#[test]
fn seed_admission_one_push_costs_one_token_across_the_gate_and_the_engine() {
    use crate::agc_service::header_gate::{apply_after_gate, block_header_gate};
    let seeds: Vec<String> = (1..=3).map(seed_hex).collect();
    let mut twin = state_over(RandomXFactory::new(4));
    let bytes = bytes_of(&seeded_chain(&mut twin, &seeds));
    let mut s = state_over(RandomXFactory::new(5));
    for (i, b) in bytes.iter().enumerate().take(2) {
        s.set_origin(peer(10 + i as u8));
        let tip = s.tip().unwrap().unwrap().height;
        let gate = block_header_gate(&s, tip, b);
        apply_after_gate(&mut s, gate, b).unwrap_or_else(|e| panic!("push {i} costs one token, so the burst of two covers both: {e:?}"));
    }
    s.set_origin(peer(12));
    let gate = block_header_gate(&s, 2, &bytes[2]);
    let e = apply_after_gate(&mut s, gate, &bytes[2]).expect_err("the budget of two is spent by two pushes");
    assert!(matches!(e, AgcStateError::SeedNotAdmitted { .. }), "{e:?}");
}

// ---- Story 12.26 (D-219): the credit ledger cannot be flushed by free ids -------------------------------------------------------

/// V12.16-2 gap test for M3 (`>` to `>=` at the earn site), in the tree: a sibling AT the tip's height earns nothing.
/// Since Story 19.4c only when no build was charged for it, as here.
#[test]
fn a_sibling_at_the_tips_height_earns_no_credit() {
    let mut twin = state_over(RandomXFactory::new(2));
    let main = extend(&mut twin, 2, 10);
    let mut fork_twin = state_over(RandomXFactory::new(2));
    let fork = extend(&mut fork_twin, 2, 77);
    let mut s = state_over(randomx());
    s.set_origin(None);
    for b in &main {
        s.apply_block(b).unwrap();
    }
    s.set_origin(peer(4));
    s.check_headers_bytes(0, &headers_of(&fork)).expect("a valid two-header sibling branch from genesis");
    assert_eq!(s.seeds.credits(&[4; 32]), 0, "height 2 equals the tip (2): no credit");
}

/// A sync peer that serves one header (and no body): the header of a block whose proof of work misses the target.
struct BadHeaderPeer {
    header: crate::proto::core::AgcBlockHeader,
    hash: FixedHash,
    id: Vec<u8>,
}

#[async_trait::async_trait]
impl AgcSyncPeer for BadHeaderPeer {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(Some((1, self.hash)))
    }
    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        Ok(points.iter().find(|(h, _)| *h == 0).map(|(h, _)| *h))
    }
    async fn headers(&self, _s: u64, _c: u64) -> Result<Vec<crate::proto::core::AgcBlockHeader>, AgcSyncError> {
        Ok(vec![self.header.clone()])
    }
    async fn blocks(&self, _s: u64, _c: u64) -> Result<Vec<crate::proto::core::AgcBlock>, AgcSyncError> {
        Err(AgcSyncError::Transport("no body: the header gate must refuse first".into()))
    }
    fn origin(&self) -> Option<Vec<u8>> {
        Some(self.id.clone())
    }
}

/// V12.16-3: real state, real origin, real synchronizer, real host. A sync peer whose header makes the node BUILD a VM for a never-seen
/// seed and then misses the target loses its credit and is classed as bad proof of work, which bans.
#[tokio::test]
async fn a_sync_peer_whose_admitted_build_ends_in_bad_pow_is_banned_through_the_real_host() {
    use crate::agc_service::ban_policy::FaultClass;
    let hard = high_difficulty_rules(32);
    let mut s = AgcChainState::open_with(NET, hard.clone(), Box::new(MemAtomicStore::new()), ModelCheck::default(), RandomXFactory::new(1)).unwrap();
    s.apply_genesis().unwrap();
    let mut block = build(&mut s, Build::new(Vec::new(), 10));
    let seed = seed_hex(7);
    let mm_hash = block.header.merge_mining_hash_for_network(NET);
    let mut found = false;
    for nonce in 0..2_000u32 {
        block.header.pow = monero_pow_for(&hard, block.header.height, mm_hash, &seed, Some(nonce));
        let achieved = monero_randomx_difficulty(&AgcHeaderView::new(&block.header, NET), &RandomXFactory::new(1), &s.aux_chain_id(), &hard).unwrap();
        if achieved.as_u64() < 32 {
            found = true;
            break;
        }
    }
    assert!(found, "a nonce missing the target");

    let factory = RandomXFactory::new(3);
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(ChainModelHost::start(NET, hard, dir.path(), LMDBConfig::default(), factory.clone()).unwrap());
    host.apply_genesis().unwrap();
    let builds = factory.builds().unwrap();
    let peer_id = vec![5u8; 32];
    // The peer is one this node dialled, marked through the real host command (it holds no credit yet: the build is admitted by the dialled allowance, Story 19.5).
    host.mark_outbound_peer(peer_id.clone()).unwrap();
    assert_eq!(host.outbound_slots_for_test(), 1, "the host command reached the state: one reserved slot (a no-op mark would leave 0)");
    let peer = BadHeaderPeer {
        header: crate::proto::core::AgcBlockHeader::from(&block.header),
        hash: block.header.hash_for_network(NET),
        id: peer_id,
    };
    let e = AgcSynchronizer::new(host.clone()).sync_with(&peer).await.expect_err("bad proof of work");
    assert!(matches!(e, AgcSyncError::BadProofOfWork(_)), "{e:?}");
    assert_eq!(factory.builds().unwrap() - builds, 1, "the build was admitted by the real host (the dialled allowance)");
    let class = FaultClass::of_sync_error(&e).expect("a fault");
    assert_eq!(class, FaultClass::BadProofOfWork);
    assert!(class.term().is_some(), "and that class bans");
    assert_eq!(host.tip().unwrap().unwrap().height, 0, "nothing was applied");
    assert_eq!(host.outbound_slots_for_test(), 0, "the bad-PoW burn freed the dialled peer's slot under the same id the dial marked");
}
