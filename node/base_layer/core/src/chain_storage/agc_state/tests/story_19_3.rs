// Copyright 2026. The AggoraCoin Project
//
// Story 19.3 (D-857 (a) and (d), D-911): **the 1.010 per-block rise cap, through the state's own paths.** The rule itself is tested as a pure
// function and on a bare window in `proof_of_work/target_difficulty_window.rs` (`story_19_3_*`); here the node's three readers of it are held
// together on chains where it BINDS for hundreds of blocks: `target_for` (the live path), the legacy walk, a reorg's branch pre-check, two
// nodes that saw different stamps, a header-sync window fed from the headers alone, a pruned node, and a restart.
//
// THE FIXTURE. `seeded_state` chains (chain-index records, no blocks and no proofs of work) under MainNet's difficulty figures on LocalNet's
// other constants: floor 600,000, maximum `Difficulty::max()`, 60 s, 90 blocks. Each record's target is the rule's own answer for its height
// (`grow`, through the node's window), so the chains are ones the node would have accepted. A 1,500-block script: 300 blocks at 10 kH/s (the
// floor is the equilibrium), then 4 MH/s, so the target climbs by the cap for about 600 blocks, then 1,000 H/s, so it falls.
//
// NOT HERE. The ten-process leg (two nodes fed different stamps on a network whose difficulty can move, a reorg across the rule up to 1,440
// deep, a reorg that replaces block 1, a SIGKILL restart) is owed to Story 19.17b of epics.md on Story 19.13b's profile (D-857 (d), DW-1916):
// LocalNet's `min == max == 1` makes the cap a no-op there.
//
//   cd node && cargo test --release --no-default-features -p tari_core --lib -- --test-threads=1 story_19_3_
use std::collections::HashMap;

use tari_common_types::types::{FixedHash, HashOutput};
use tari_node_components::blocks::{BlockHeader, BlockHeaderAccumulatedData, ChainHeader};
use tari_transaction_components::tari_proof_of_work::DifficultyAdjustment;

use super::{
    story_6_4_pruning::{payment_chain, Rig, TIP},
    *,
};
use crate::{
    blocks::agc_block::AgcHeaderView,
    chain_storage::{
        legacy_difficulty_walk::{target_difficulty_for_next_block, ChainHeaderSource},
        ChainStorageError,
        TargetDifficulties,
    },
    proof_of_work::lwma_diff::LinearWeightedMovingAverage,
};

const FLOOR: u64 = 600_000;
const CHAIN: u64 = 1_500;

/// MainNet's difficulty figures (floor 600,000, maximum `Difficulty::max()`, 60 s) on LocalNet's other constants.
fn rules_mainnet_difficulty() -> BaseNodeConsensusManager {
    rules_with(|b| {
        b.clear_proof_of_work().add_proof_of_work(ALGO, PowAlgorithmConstants {
            min_difficulty: Difficulty::from_u64(FLOOR).unwrap(),
            max_difficulty: Difficulty::max(),
            target_time: 60,
        })
    })
}

/// The genesis record's `(timestamp, target, adjusted)`, as `apply_genesis` writes it.
fn genesis_sample(rules: &BaseNodeConsensusManager) -> (u64, u64, u64) {
    let s = seeded_state(rules.clone(), &[]);
    let g = s.require_record(0).unwrap();
    (g.timestamp, g.target_difficulty, g.adjusted_target)
}

/// What a grown chain is: its samples above the genesis (heights `1..=n`), and how many of them the cap held under the LWMA.
struct Grown {
    samples: Vec<(u64, u64, u64)>,
    binding: usize,
}

/// Grows `n` blocks above `prefix` (the genesis sample first, then heights `1..`): each block's target is the node's window over the last
/// `window + 1` samples (as `target_for` builds it), and its stamp is `stamp(height, target, stamps so far)`.
fn grow(
    rules: &BaseNodeConsensusManager,
    prefix: &[(u64, u64, u64)],
    n: u64,
    mut stamp: impl FnMut(u64, u64, &[u64]) -> u64,
) -> Grown {
    let mut all: Vec<(u64, u64, u64)> = prefix.to_vec();
    let mut binding = 0;
    for _ in 0..n {
        let height = all.len() as u64;
        let c = rules.consensus_constants(height);
        let (min, max) = (c.min_pow_difficulty(ALGO), c.max_pow_difficulty(ALGO));
        let capacity = c.difficulty_block_window() as usize + 1;
        let from = all.len().saturating_sub(capacity);
        let mut window = rules.new_target_difficulty(ALGO, height).unwrap();
        let mut raw = LinearWeightedMovingAverage::new(c.difficulty_block_window() as usize, c.pow_target_block_interval(ALGO)).unwrap();
        for (t, target, adjusted) in &all[from..] {
            window.add_back(EpochTime::from(*t), Difficulty::from_u64(*target).unwrap(), Difficulty::from_u64(*adjusted).unwrap());
            raw.add_back(EpochTime::from(*t), Difficulty::from_u64(*target).unwrap(), Difficulty::from_u64(*adjusted).unwrap());
        }
        let pair = window.calculate_pair(min, max);
        let uncapped = raw.get_difficulty().unwrap_or(min).max(min).min(max);
        binding += usize::from(pair.base < uncapped);
        let stamps: Vec<u64> = all.iter().map(|s| s.0).collect();
        let t = stamp(height, pair.base.as_u64(), &stamps);
        all.push((t, pair.base.as_u64(), pair.adjusted.as_u64()));
    }
    Grown { samples: all[prefix.len()..].to_vec(), binding }
}

/// An honest stamp: the parent's plus the solve at `hashrate`, never under the median of the last 11 plus one.
fn honest(target: u64, hashrate: u64, stamps: &[u64]) -> u64 {
    let mut recent: Vec<u64> = stamps[stamps.len().saturating_sub(11)..].to_vec();
    recent.sort_unstable();
    let median = recent[recent.len() / 2];
    (stamps[stamps.len() - 1] + (target / hashrate).clamp(1, 7_200)).max(median + 1)
}

/// The 1,500-block script of the head of this file; `skew(height)` is added to each stamp (0 for the honest chain).
fn script(rules: &BaseNodeConsensusManager, skew: impl Fn(u64) -> u64) -> Grown {
    let g = genesis_sample(rules);
    grow(rules, &[g], CHAIN, |h, target, stamps| {
        let hashrate = match h {
            ..=300 => 10_000,
            301..=1_000 => 4_000_000,
            _ => 1_000,
        };
        honest(target, hashrate, stamps) + skew(h)
    })
}

fn rising() -> (BaseNodeConsensusManager, Grown) {
    let rules = rules_mainnet_difficulty();
    let grown = script(&rules, |_| 0);
    assert!(grown.binding >= 500, "the cap binds for hundreds of blocks: {}", grown.binding);
    (rules, grown)
}

fn sample(s: &(u64, u64, u64)) -> WindowSample {
    WindowSample { timestamp: s.0, target: s.1, adjusted: s.2 }
}

/// **The state's `target_for` gives each record's own target**: the chain is one the node would have built, at every height.
fn assert_targets_are_the_records(s: &AgcChainState<ModelCheck>, samples: &[(u64, u64, u64)], what: &str) {
    for (i, (_, target, adjusted)) in samples.iter().enumerate() {
        let got = s.target_for(i as u64, i as u64, &[]).unwrap();
        assert_eq!((got.base.as_u64(), got.adjusted.as_u64()), (*target, *adjusted), "{what}: height {}", i + 1);
    }
}

/// T5.1. **`target_for` equals the legacy walk while the cap binds** (the DW-115 differential of `tests.rs`, on a chain whose difficulty
/// rises by the cap for about 600 blocks). The wrong rule it lets through: none: a cap in one reader and not the other (mutant m6: the cap in
/// `calculate_pair` only, the legacy walk's caller reading `calculate`) differs on every binding height.
#[test]
fn story_19_3_target_for_equals_the_legacy_walk_while_the_cap_binds() {
    struct MemoryChain(HashMap<HashOutput, ChainHeader>);
    impl ChainHeaderSource for MemoryChain {
        fn fetch_chain_header(&self, hash: &HashOutput) -> Result<ChainHeader, ChainStorageError> {
            self.0.get(hash).cloned().ok_or_else(|| ChainStorageError::UnexpectedResult(format!("no header for {hash}")))
        }
    }
    let (rules, grown) = rising();
    let s = seeded_state(rules.clone(), &grown.samples);
    assert_targets_are_the_records(&s, &grown.samples, "the rising chain");

    let genesis = s.require_record(0).unwrap();
    let mut pairs = vec![(genesis.timestamp, genesis.target_difficulty)];
    pairs.extend(grown.samples.iter().map(|(t, target, _)| (*t, *target)));
    let (mut headers, mut hashes, mut prev_hash) = (HashMap::new(), Vec::new(), FixedHash::zero());
    for (height, (timestamp, target)) in pairs.iter().enumerate() {
        let mut header = BlockHeader::new(0);
        header.pow = ProofOfWork::new(ALGO);
        header.timestamp = EpochTime::from(*timestamp);
        header.height = height as u64;
        header.prev_hash = prev_hash;
        let hash = header.hash();
        let mut accum = BlockHeaderAccumulatedData::genesis(hash, Default::default());
        accum.target_difficulty = Difficulty::from_u64(*target).unwrap();
        headers.insert(hash, ChainHeader::try_construct(header, accum).unwrap());
        hashes.push(hash);
        prev_hash = hash;
    }
    let legacy = MemoryChain(headers);
    for h in 0..=CHAIN {
        let window = target_difficulty_for_next_block(&legacy, &rules, ALGO, &hashes[h as usize]).unwrap();
        let c = rules.consensus_constants(h + 1);
        let (min, max) = (c.min_pow_difficulty(ALGO), c.max_pow_difficulty(ALGO));
        let want = window.calculate_pair(min, max);
        assert_eq!(window.calculate(min, max), want.base, "height {}: calculate and calculate_pair", h + 1);
        let got = s.target_for(h, h, &[]).unwrap();
        assert_eq!(got, want, "AGC and the legacy walk disagree on the target for height {}: A CHAIN SPLIT, escalate", h + 1);
    }
}

/// T5.2. **A reorg across the rule gives the replayed targets.** A fork at each depth below the tip, a 90-block branch whose stamps differ
/// from the old branch's: the branch pre-check (`target_for(parent, fork, branch)`) equals the target a state built from scratch over the
/// fork and the branch gives, at every block of the branch. The wrong rule it lets through: none: a pre-check that read the abandoned
/// chain's records above the fork, or a cap that read a record of the old branch as the parent, differs at the branch's first heights.
#[test]
fn story_19_3_a_reorg_across_the_rule_gives_the_replayed_targets() {
    let (rules, grown) = rising();
    let s = seeded_state(rules.clone(), &grown.samples);
    let g = genesis_sample(&rules);
    let mut differs_in_all = 0;
    for depth in [1u64, 11, 90, 91, 720, 1_439, 1_440] {
        let fork = CHAIN - depth;
        let mut prefix = vec![g];
        prefix.extend_from_slice(&grown.samples[..fork as usize]);
        // The branch: a miner at 3x the old chain's hash rate, so its stamps differ and its targets climb by the cap.
        let branch = grow(&rules, &prefix, 90, |_, target, stamps| honest(target, 3_000_000, stamps) + 7);
        let mut whole = grown.samples[..fork as usize].to_vec();
        whole.extend_from_slice(&branch.samples);
        let fresh = seeded_state(rules.clone(), &whole);
        let samples: Vec<WindowSample> = branch.samples.iter().map(sample).collect();
        let mut differs_from_old = 0;
        for k in 0..=90usize {
            let parent = fork + k as u64;
            let got = s.target_for(parent, fork, &samples[..k]).unwrap();
            let want = fresh.target_for(parent, parent, &[]).unwrap();
            assert_eq!(got, want, "depth {depth}, branch block {k}: the pre-check against the replay");
            if k < 90 {
                assert_eq!(got.base.as_u64(), branch.samples[k].1, "depth {depth}, branch block {k}: the branch's own target");
            }
            if parent < CHAIN {
                differs_from_old += usize::from(got != s.target_for(parent, parent, &[]).unwrap());
            }
        }
        // Where both chains climb by the cap (depth 720) or both sit at the floor (near the tip) the targets can agree although the stamps
        // differ; from the floor phase (depths 1,439 and 1,440) the 3 MH/s branch climbs while the old chain stays at the floor.
        assert!(depth < 1_439 || differs_from_old > 0, "depth {depth}: the branch's targets are not the old chain's");
        differs_in_all += differs_from_old;
    }
    assert!(differs_in_all > 100, "the branches are not the old chain: {differs_in_all}");
}

/// A node built from STAMPS ALONE: from the genesis, each record's target is what this state's own `target_for` answers for that height,
/// written, committed, then the next. Not `grow` (whose window is built outside the state): the records come from the state's own reader.
fn replayed(rules: &BaseNodeConsensusManager, stamps: &[u64]) -> AgcChainState<ModelCheck> {
    let mut s = seeded_state(rules.clone(), &[]);
    let mut accumulated = s.record(0).unwrap().unwrap().accumulated_difficulty;
    for (i, timestamp) in stamps.iter().enumerate() {
        let height = i as u64 + 1;
        let pair = s.target_for(height - 1, height - 1, &[]).unwrap();
        accumulated += u128::from(pair.base.as_u64());
        let record = ChainRecord {
            hash: [(height % 251) as u8 + 1; 32],
            timestamp: *timestamp,
            target_difficulty: pair.base.as_u64(),
            adjusted_target: pair.adjusted.as_u64(),
            generated_after: 0,
            accumulated_difficulty: accumulated,
            block_bytes: 1_000,
            coinbase: None,
            seed: None,
            seed_first_seen: false,
            first_index: 0,
            leaf_count: 0,
            public_notes: Vec::new(),
            two_input_spent: 0,
        };
        s.write_record(height, &record).unwrap();
        s.commit_unaligned_for_fixture().unwrap();
        s.tip = Some(Tip { height, hash: FixedHash::from(record.hash) });
    }
    s
}

/// T5.3. **Two nodes fed different stamps get one target per height.** Node A's chain carries the honest stamps. Node B's first 100
/// blocks carry A's stamp of the same height plus a skew of 0 to 240 s (the future-time limit) that does NOT accumulate: each B stamp is
/// `A's stamp + skew(h)`, raised to the median of B's last 11 plus one where needed, which stays within 240 s of A's stamp because A's
/// stamps rise (the test asserts the bound at every height); after block 100 B mines honestly on its own chain. B's own targets therefore
/// differ. B then judges A's chain as a branch from the genesis, and a third node built from A's STAMPS alone (`replayed`: each target
/// the state's own `target_for`, not `grow`'s window) holds A's records and answers the same. At every height all three agree. The heights
/// where A and B held different chains are NOT compared with each other: they were different chains, and their targets differ by right.
#[test]
fn story_19_3_two_nodes_fed_different_stamps_get_one_target_per_height() {
    let rules = rules_mainnet_difficulty();
    let a = script(&rules, |_| 0);
    let a_stamps: Vec<u64> = a.samples.iter().map(|x| x.0).collect();
    let g = genesis_sample(&rules);
    let b = grow(&rules, &[g], CHAIN, |h, target, stamps| {
        if h <= 100 {
            let mut recent: Vec<u64> = stamps[stamps.len().saturating_sub(11)..].to_vec();
            recent.sort_unstable();
            (a_stamps[h as usize - 1] + (h * 37) % 241).max(recent[recent.len() / 2] + 1)
        } else {
            let hashrate = if h <= 1_000 { 4_000_000 } else { 1_000 };
            honest(target, hashrate, stamps)
        }
    });
    for h in 0..100usize {
        let skew = b.samples[h].0 - a.samples[h].0;
        assert!(skew <= 240, "height {}: B's stamp is {skew} s after A's, past the future-time limit", h + 1);
    }
    assert!(a.samples[..100].iter().zip(&b.samples[..100]).any(|(x, y)| x.0 != y.0), "the stamps differ");
    assert!(a.samples.iter().zip(&b.samples).any(|(x, y)| x.1 != y.1), "B's own targets differ: another chain");
    let node_a = seeded_state(rules.clone(), &a.samples);
    let node_b = seeded_state(rules.clone(), &b.samples);
    assert_targets_are_the_records(&node_b, &b.samples, "node B's own chain");
    let rebuilt = replayed(&rules, &a_stamps);
    for (h, x) in a.samples.iter().enumerate() {
        let r = rebuilt.require_record(h as u64 + 1).unwrap();
        assert_eq!((r.target_difficulty, r.adjusted_target), (x.1, x.2), "height {}: the replayed node's record is A's", h + 1);
    }
    let branch: Vec<WindowSample> = a.samples.iter().map(sample).collect();
    for h in 0..=CHAIN {
        let at_a = node_a.target_for(h, h, &[]).unwrap();
        // B, still on its own chain, judging A's chain as a branch from the genesis.
        let at_b = node_b.target_for(h, 0, &branch[..h as usize]).unwrap();
        assert_eq!(at_b, at_a, "height {}: B judging A's chain", h + 1);
        assert_eq!(rebuilt.target_for(h, h, &[]).unwrap(), at_a, "height {}: the node built from A's stamps alone", h + 1);
    }
    assert_targets_are_the_records(&node_a, &a.samples, "node A");
}

/// T5.4. **A later-joining header-sync node gets the same targets** (D-911: header sync feeds the RECORDED base). `TargetDifficulties` fed
/// from the headers alone (the backoff lookback through `push_algo`, then `add_back_parts` with each header's recorded target) gives, at
/// every height, the base and adjusted target `target_for` gives; and the recorded base it is fed IS the base it computed for that height.
/// A joiner that starts mid-chain fills its window from its first header and agrees from there. The wrong rule it lets through: none: a
/// window fed the adjusted target, or a cap that read anything but the last entry, differs on the binding heights.
#[test]
fn story_19_3_a_later_joining_header_sync_node_gets_the_same_targets() {
    let (rules, grown) = rising();
    let s = seeded_state(rules.clone(), &grown.samples);
    let mut headers = vec![genesis_sample(&rules)];
    headers.extend_from_slice(&grown.samples);
    let capacity = rules.consensus_constants(1).difficulty_block_window() as usize + 1;
    // From the genesis, and joiners whose first header is mid-chain (one in the climb, one at its end, one in the fall).
    for start in [0usize, 400, 700, 1_200] {
        let mut targets = TargetDifficulties::new(&rules, start as u64 + 1).unwrap();
        // The lookback before the window: algorithms only.
        for _ in start.saturating_sub(MAX_BACKOFF_RUN_LOOKBACK)..start {
            targets.push_algo(ALGO);
        }
        let mut checked = 0u64;
        for (h, (stamp, recorded, _)) in headers.iter().enumerate().skip(start) {
            // The window holds headers start..h-1. It is the window `target_for` builds for height h once it holds `capacity` of them (or
            // every header from the genesis); before that a joiner has not yet filled it and is not compared.
            if h >= 1 && (start == 0 || h - start >= capacity) {
                let c = rules.consensus_constants(h as u64);
                let pair = targets.get(ALGO).unwrap().calculate_pair(c.min_pow_difficulty(ALGO), c.max_pow_difficulty(ALGO));
                assert_eq!(pair, s.target_for(h as u64 - 1, h as u64 - 1, &[]).unwrap(), "joiner from {start}: height {h}");
                assert_eq!(pair.base.as_u64(), *recorded, "joiner from {start}: height {h}: header sync feeds the recorded base");
                checked += 1;
            }
            let c = rules.consensus_constants(h as u64);
            targets.update_algos(&rules, h as u64 + 1).unwrap();
            targets.add_back_parts(ALGO, EpochTime::from(*stamp), Difficulty::from_u64(*recorded).unwrap(), &c).unwrap();
        }
        let want = if start == 0 { CHAIN } else { CHAIN + 1 - (start + capacity) as u64 };
        assert_eq!(checked, want, "joiner from {start}");
    }
}

use crate::proof_of_work::MAX_BACKOFF_RUN_LOOKBACK;

/// T5.5. **A pruned node gets the same targets.** Story 6.4's pruned rig (the engine, the kept blocks and the pruner, `prune` on) and the
/// same chain unpruned: `target_for` is equal at every height, every chain record the window reads is still there below the floor
/// (pruning drops the proofs and the undo journals, never a record), and a height neither can serve (above the tip) is refused by the same
/// named error, never answered with another number. The chain is LocalNet's (`min == max == 1`, real blocks; the cap is a no-op there by
/// arithmetic): the same property on a chain where the cap binds is `story_19_3_a_pruned_node_gets_the_same_targets_where_the_cap_binds` below.
#[test]
fn story_19_3_a_pruned_node_gets_the_same_targets() {
    let (mut pruned, mut whole) = (Rig::new(true), Rig::new(false));
    for b in payment_chain() {
        pruned.apply(b);
        whole.apply(b);
    }
    let floor = pruned.floor();
    assert!(floor > 100, "the chain crosses the floor: {floor}");
    assert!(pruned.s.journals_evicted_through().unwrap().is_some(), "the rig pruned");
    for h in 0..=TIP {
        assert_eq!(pruned.s.require_record(h).unwrap(), whole.s.require_record(h).unwrap(), "height {h}: the record survives pruning");
        assert_eq!(pruned.s.target_for(h, h, &[]).unwrap(), whole.s.target_for(h, h, &[]).unwrap(), "height {h}");
    }
    // The deepest branch a pruned node must still judge: a fork at its floor, its window reaching below the floor.
    let floor_branch: Vec<WindowSample> = (1..=5u64)
        .map(|k| {
            let r = whole.s.require_record(floor + k).unwrap();
            WindowSample { timestamp: r.timestamp + 3, target: r.target_difficulty, adjusted: r.adjusted_target }
        })
        .collect();
    for k in 0..=5usize {
        let parent = floor + k as u64;
        assert_eq!(
            pruned.s.target_for(parent, floor, &floor_branch[..k]).unwrap(),
            whole.s.target_for(parent, floor, &floor_branch[..k]).unwrap(),
            "a branch from the floor, block {k}"
        );
    }
    for s in [&pruned.s, &whole.s] {
        let e = s.target_for(TIP + 1, TIP + 1, &[]).expect_err("above the tip");
        assert!(matches!(e, AgcStateError::MissingRecord(h) if h == TIP + 1), "{e:?}");
    }
}

/// T5.5, on a chain where the cap BINDS. The rising 1,500-block chain under MainNet's difficulty figures, pruned the way Story 6.4 prunes a
/// state (`set_prune_journals(true)`, the floor, `evict_journals_below_floor` run until it has caught up; the state holds no kept blocks to
/// prune), with the floor put in the climb (the hook `rewind_floor_override`; the chain is shorter than `MAX_REWIND_DEPTH` above its climb):
/// every height the pruned node must validate (every block above the floor, and a branch from the floor whose window reaches below it)
/// gets the unpruned node's target, and the window's records below the floor are still there. A pruned node that could not serve such a
/// height would be a finding (the spec's rule: a ledger entry, severity high, and the test ignored as red); none is found.
#[test]
fn story_19_3_a_pruned_node_gets_the_same_targets_where_the_cap_binds() {
    let (rules, grown) = rising();
    let whole = seeded_state(rules.clone(), &grown.samples);
    for floor in [400u64, 700] {
        let mut pruned = seeded_state(rules.clone(), &grown.samples);
        pruned.set_prune_journals(true);
        pruned.hooks.rewind_floor_override = Some(floor);
        for _ in 0..=floor {
            pruned.evict_journals_below_floor().unwrap();
            pruned.commit_unaligned_for_fixture().unwrap();
        }
        assert_eq!(pruned.journals_evicted_through().unwrap(), Some(floor - 1), "pruned through the floor");
        let window = rules.consensus_constants(floor).difficulty_block_window() as u64;
        for h in floor - window - 1..=CHAIN {
            assert_eq!(pruned.require_record(h).unwrap(), whole.require_record(h).unwrap(), "floor {floor}, height {h}: the record survives");
        }
        let mut binding = 0;
        for h in floor..=CHAIN {
            let got = pruned.target_for(h, h, &[]).unwrap();
            assert_eq!(got, whole.target_for(h, h, &[]).unwrap(), "floor {floor}, height {}", h + 1);
            // A height where the target rose by the whole step the cap allows over the parent's recorded target: the cap bound there.
            let p = u128::from(whole.require_record(h).unwrap().target_difficulty);
            binding += usize::from(u128::from(got.base.as_u64()) == (p * 1010 / 1000).max(p + 1));
        }
        assert!(binding >= 100, "floor {floor}: the cap binds on the heights compared: {binding}");
        let floor_branch: Vec<WindowSample> = (1..=90u64)
            .map(|k| {
                let r = whole.require_record(floor + k).unwrap();
                WindowSample { timestamp: r.timestamp + 3, target: r.target_difficulty, adjusted: r.adjusted_target }
            })
            .collect();
        for k in 0..=90usize {
            let parent = floor + k as u64;
            assert_eq!(
                pruned.target_for(parent, floor, &floor_branch[..k]).unwrap(),
                whole.target_for(parent, floor, &floor_branch[..k]).unwrap(),
                "floor {floor}: a branch from the floor, block {k}"
            );
        }
        let e = pruned.target_for(CHAIN + 1, CHAIN + 1, &[]).expect_err("above the tip");
        assert!(matches!(e, AgcStateError::MissingRecord(h) if h == CHAIN + 1), "{e:?}");
    }
}

/// The first nonce whose real RandomX difficulty reaches `target`.
fn ground(s: &AgcChainState<ModelCheck>, rules: &BaseNodeConsensusManager, block: AgcBlock, target: u64) -> AgcBlock {
    (0..20_000u32)
        .map(|nonce| {
            let mut b = block.clone();
            let hash = b.header.merge_mining_hash_for_network(NET);
            b.header.pow = monero_pow_for(rules, b.header.height, hash, &seed_for_height(1), Some(nonce));
            b
        })
        .find(|b| {
            let view = AgcHeaderView::new(&b.header, NET);
            monero_randomx_difficulty(&view, &randomx(), &s.aux_chain_id(), rules).expect("a proof of work").as_u64() >= target
        })
        .unwrap_or_else(|| panic!("no nonce reaches {target}"))
}

/// T5.6. **A restart reads the same targets.** THE MAIN RESTART, a NORMAL open (`open_with`, every start-up check on): a real LMDB node over
/// real merge-mined blocks on a chain where the cap binds at every block (floor 1, blocks 10 s apart against 60 s, so the node's raw LWMA
/// asks for more than the cap allows each time: asserted), closed, reopened from disk by the same open a node makes at start-up; every
/// `target_for` is unchanged, and the chain continues to the next block under the same rule. A SECOND check, on the 1,500-block chain
/// whose cap binds for hundreds of blocks: its records are written to an LMDB store, the state dropped and opened again; those records
/// are a fixture not aligned with the engines, so that reopen is the repair open (`open_inner(.., true)`), which skips only the alignment
/// check and reads the chain index from disk as any open does. The wrong rule it lets through: a cap whose figure lived in state that a
/// restart drops (there is none: it is a module constant) would differ after the reopen.
#[test]
fn story_19_3_a_restart_reads_the_same_targets() {
    // The main restart: a normal open over real blocks.
    let rules = rules_unclamped();
    let open = |dir: &std::path::Path| {
        AgcChainState::open_with(NET, rules.clone(), Box::new(LmdbAtomicStore::open(dir, LMDBConfig::default()).unwrap()), ModelCheck::default(), randomx())
            .unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let mut s = open(dir.path());
    s.apply_genesis().unwrap();
    const BLOCKS: u64 = 24;
    for i in 0..BLOCKS {
        let tip = s.tip().unwrap().unwrap().height;
        let t = s.target_for(tip, tip, &[]).unwrap();
        let want = if tip == 0 { 1 } else { tip + 1 };
        assert_eq!(t.base.as_u64(), want, "block {}: one step a block under 100 (the cap binds)", tip + 1);
        if tip >= 1 {
            let c = rules.consensus_constants(tip + 1);
            let mut raw = LinearWeightedMovingAverage::new(c.difficulty_block_window() as usize, c.pow_target_block_interval(ALGO)).unwrap();
            for h in tip.saturating_sub(c.difficulty_block_window())..=tip {
                let r = s.require_record(h).unwrap();
                raw.add_back(EpochTime::from(r.timestamp), Difficulty::from_u64(r.target_difficulty).unwrap(), Difficulty::from_u64(r.adjusted_target).unwrap());
            }
            assert!(raw.get_difficulty().unwrap() > t.base, "block {}: the raw LWMA asks for more than the cap allows", tip + 1);
        }
        let template = build(&mut s, Build::new(Vec::new(), 19_300 + i));
        let block = ground(&s, &rules, template, t.adjusted.as_u64());
        s.apply_block(&block).unwrap();
    }
    let before: Vec<AdjustedTarget> = (0..=BLOCKS).map(|h| s.target_for(h, h, &[]).unwrap()).collect();
    drop(s);
    let mut s = open(dir.path());
    assert_eq!(s.tip().unwrap().unwrap().height, BLOCKS);
    for h in 0..=BLOCKS {
        assert_eq!(s.target_for(h, h, &[]).unwrap(), before[h as usize], "after the reopen: height {}", h + 1);
    }
    let next = before[BLOCKS as usize];
    let template = build(&mut s, Build::new(Vec::new(), 19_399));
    let block = ground(&s, &rules, template, next.adjusted.as_u64());
    s.apply_block(&block).expect("the chain continues under the same rule");
    let r = s.require_record(BLOCKS + 1).unwrap();
    assert_eq!((r.target_difficulty, r.adjusted_target), (next.base.as_u64(), next.adjusted.as_u64()));
    drop(s);

    // The second check: the 1,500-block chain the cap holds for hundreds of blocks, through the repair open (an unaligned fixture).
    let (rules, grown) = rising();
    let dir = tempfile::tempdir().unwrap();
    let lmdb = |dir: &std::path::Path| Box::new(LmdbAtomicStore::open(dir, LMDBConfig::default()).unwrap());
    let before: Vec<AdjustedTarget> = {
        let mut s = AgcChainState::open_with(NET, rules.clone(), lmdb(dir.path()), ModelCheck::default(), randomx()).unwrap();
        s.apply_genesis().unwrap();
        let mut accumulated = s.record(0).unwrap().unwrap().accumulated_difficulty;
        for (i, (timestamp, target, adjusted)) in grown.samples.iter().enumerate() {
            let height = i as u64 + 1;
            accumulated += u128::from(*target);
            let mut record = s.record(0).unwrap().unwrap();
            record.hash = [(height % 251) as u8 + 1; 32];
            record.timestamp = *timestamp;
            record.target_difficulty = *target;
            record.adjusted_target = *adjusted;
            record.accumulated_difficulty = accumulated;
            s.write_record(height, &record).unwrap();
        }
        s.commit_unaligned_for_fixture().unwrap();
        (0..=CHAIN).map(|h| s.target_for(h, h, &[]).unwrap()).collect()
    };
    let s = AgcChainState::open_inner(NET, rules.clone(), lmdb(dir.path()), ModelCheck::default(), randomx(), true, None).unwrap();
    for h in 0..=CHAIN {
        assert_eq!(s.target_for(h, h, &[]).unwrap(), before[h as usize], "after the reopen: height {}", h + 1);
    }
    assert_eq!(before[..CHAIN as usize].iter().map(|t| t.base.as_u64()).collect::<Vec<_>>(), grown.samples.iter().map(|x| x.1).collect::<Vec<_>>());
}

