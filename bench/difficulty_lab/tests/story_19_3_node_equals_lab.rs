//! Story 19.3 (D-857 (a), T6): **the node's window now holds the 1.010 rise cap, and it equals the laboratory's model at every height.**
//! The node's REAL difficulty window, reached through the public `TargetDifficulties` exactly as header sync feeds it, against the lab's
//! `Chain` under `Rule::RiseCap(1_010)`, over line L10's six scripted chains and a 99 % pool driven to `Difficulty::max()`. Unlike Story
//! 19.2e's L10 (which wrote the cap on the node's side, `on_the_node`), nothing here re-applies the cap: the node's own `base` is compared.
//! Plus the node's `capped_rise` against the lab's `capped_step` on the grid of the node's test 1. `[CANDIDATE]` `[SIMULATION]`; nothing
//! clears I-9.
//!
//!   cd bench/difficulty_lab && cargo +1.95.0 test --release --no-default-features story_19_3_

mod difficulty_lab {
    use agc_difficulty_lab::pass_lines_2e::*;
    use agc_difficulty_lab::*;
    use tari_common::configuration::Network;
    use tari_core::chain_storage::TargetDifficulties;
    use tari_core::consensus::BaseNodeConsensusManager;
    use tari_core::proof_of_work::{capped_rise, lwma_diff::LinearWeightedMovingAverage};
    use tari_transaction_components::consensus::consensus_constants::{PowAlgorithmConstants, AGC_DIFFICULTY_RISE_CAP_PERMILLE, POW_BACKOFF_DISABLED};
    use tari_transaction_components::consensus::ConsensusConstantsBuilder;
    use tari_transaction_components::tari_proof_of_work::{Difficulty, DifficultyAdjustment, PowAlgorithm};
    use tari_utilities::epoch_time::EpochTime;

    const ALGO: PowAlgorithm = PowAlgorithm::RandomXM;
    const RULE: Rule = Rule::RiseCap(1_010);

    fn mainnet_rules() -> BaseNodeConsensusManager {
        BaseNodeConsensusManager::builder(Network::MainNet).build().expect("MainNet rules")
    }

    /// The node's window rules on a copy of the constants with a floor of 1 (60 s, 90 blocks, backoff off, as MainNet).
    fn tiny_floor_rules() -> BaseNodeConsensusManager {
        let constants = ConsensusConstantsBuilder::new(Network::LocalNet)
            .clear_proof_of_work()
            .with_difficulty_block_window(90)
            .with_pow_backoff_cap(POW_BACKOFF_DISABLED)
            .add_proof_of_work(ALGO, PowAlgorithmConstants { min_difficulty: Difficulty::min(), max_difficulty: Difficulty::max(), target_time: 60 })
            .build();
        BaseNodeConsensusManager::builder(Network::LocalNet).add_consensus_constants(constants).build().expect("tiny-floor rules")
    }

    #[derive(Default, Debug)]
    struct Seen {
        compared: usize,
        differences: usize,
        first_difference: Option<String>,
        /// Heights where the target rose by exactly the cap's step over the parent (the cap bound, or the LWMA asked exactly that).
        at_the_cap: usize,
        /// Heights where the node's figure is BELOW the uncapped figure of its own real LWMA fed the same entries (clamped): the cap bound.
        binding: usize,
        saturated: usize,
    }

    struct Walk {
        rules: BaseNodeConsensusManager,
        targets: TargetDifficulties,
        ch: Chain,
        fed: usize,
        /// The node's real LWMA, uncapped, fed the same recorded entries as the window.
        raw: LinearWeightedMovingAverage,
        seen: Seen,
    }

    impl Walk {
        fn new(rules: BaseNodeConsensusManager, c: Constants) -> Walk {
            let targets = TargetDifficulties::new(&rules, 1).expect("windows");
            let k = rules.consensus_constants(1);
            let raw = LinearWeightedMovingAverage::new(k.difficulty_block_window() as usize, k.pow_target_block_interval(ALGO)).expect("an lwma");
            let mut w = Walk { rules, targets, ch: Chain::new(c, GENESIS_STAMP, GENESIS_STAMP as f64, 11), fed: 0, raw, seen: Seen::default() };
            w.catch_up();
            w
        }

        /// Feeds the lab's new entries to the node's windows, as header sync does: the RECORDED target of each.
        fn catch_up(&mut self) {
            while self.fed < self.ch.stamps().len() {
                let i = self.fed;
                let d = Difficulty::from_u64(self.ch.difficulties()[i]).expect("a recorded target");
                self.targets
                    .add_back_parts(ALGO, EpochTime::from(self.ch.stamps()[i]), d, self.rules.consensus_constants(i as u64))
                    .expect("add_back_parts");
                self.raw.add_back(EpochTime::from(self.ch.stamps()[i]), d, d);
                self.fed += 1;
            }
        }

        /// The node's own base (capped by the node) against the lab's next target, at the tip.
        fn compare(&mut self) {
            let height = self.fed as u64 - 1;
            let k = self.rules.consensus_constants(height + 1);
            let pair = self.targets.get(ALGO).expect("window").calculate_pair(k.min_pow_difficulty(ALGO), k.max_pow_difficulty(ALGO));
            let (node, lab) = (pair.base.as_u64(), self.ch.next_difficulty());
            let parent = *self.ch.difficulties().last().expect("genesis");
            self.seen.compared += 1;
            if node != lab {
                self.seen.differences += 1;
                self.seen.first_difference.get_or_insert_with(|| format!("height {height}: node {node}, lab {lab} (parent {parent})"));
            }
            let step = u64::try_from((u128::from(parent) * 1_010 / 1_000).max(u128::from(parent) + 1).min(u128::from(u64::MAX))).expect("fits");
            self.seen.at_the_cap += usize::from(height > 0 && node == step);
            let (min, max) = (k.min_pow_difficulty(ALGO).as_u64(), k.max_pow_difficulty(ALGO).as_u64());
            let uncapped = self.raw.get_difficulty().map_or(min, |d| d.as_u64().clamp(min, max));
            self.seen.binding += usize::from(node < uncapped);
            self.seen.saturated += usize::from(node == u64::MAX);
        }

        fn settle(&mut self, hashrate: f64) {
            self.ch.settle(hashrate, self.ch.c.window + 1);
            self.catch_up();
        }

        fn mine(&mut self, n: usize, hashrate: f64, solve: Solve) {
            for _ in 0..n {
                self.compare();
                self.ch.mine(hashrate, solve, Stamp::True);
                self.catch_up();
            }
        }

        fn pool(&mut self, n: usize, hashrate: f64) {
            for _ in 0..n {
                self.compare();
                self.ch.mine_two(hashrate, 990, Want::MedianPlusOne, Want::True, Solve::Exact);
                self.catch_up();
            }
        }
    }

    /// L10's six scripts (Story 19.2e), each at least `L10_MIN_BLOCKS` compared heights, then a 99 % pool at median + 1 for 3,300 blocks.
    fn scripts() -> Vec<(&'static str, Seen)> {
        let c = with_rule(RULE);
        let main = || Walk::new(mainnet_rules(), c);
        let n = L10_MIN_BLOCKS;
        let mut out = vec![];

        let mut w = main();
        w.settle(1e5);
        w.mine(n, 1e5, Solve::Random);
        out.push(("steady state", w.seen));

        let mut w = main();
        w.settle(1e5);
        w.mine(n, 1e8, Solve::Random);
        out.push(("a 1,000x join", w.seen));

        let mut w = main();
        w.settle(1e5);
        w.pool(700, 1e7);
        w.mine(n - 700, 1e5, Solve::Exact);
        out.push(("a 99 % pool at median + 1 for 700 blocks", w.seen));

        let mut w = main();
        w.settle(1e5);
        w.mine(1_000, 1e5, Solve::Random);
        w.ch.clock += 1_440.0 * 60.0;
        w.mine(n - 1_000, 1e5, Solve::Random);
        out.push(("a one-day clock gap (1,440 blocks' worth of time, no blocks)", w.seen));

        let mut w = main();
        w.mine(n, 1e8, Solve::Random);
        out.push(("a floor launch", w.seen));

        let mut tiny = c;
        tiny.min_difficulty = 1;
        let mut w = Walk::new(tiny_floor_rules(), tiny);
        w.settle(0.5);
        w.mine(n, 5.0, Solve::Random);
        out.push(("a parent under 100 on a floor of 1", w.seen));

        let mut w = main();
        w.settle(1e5);
        w.pool(3_300, 1e7);
        out.push(("a 99 % pool at median + 1 for 3,300 blocks, to Difficulty::max()", w.seen));
        out
    }

    #[test]
    fn story_19_3_the_nodes_window_equals_the_labs_cap_at_every_height() {
        assert_eq!(AGC_DIFFICULTY_RISE_CAP_PERMILLE, 1_010, "the node's figure is the lab's rule");
        let all = scripts();
        assert_eq!(all.len(), 7);
        for (name, seen) in &all {
            println!("{name}: {seen:?}");
            assert!(seen.compared >= L10_MIN_BLOCKS, "{name}: {}", seen.compared);
            assert_eq!(seen.differences, 0, "{name}: {:?}", seen.first_difference);
        }
        // the scripts bite: the target rose by the cap's step somewhere, and the pool drove it to Difficulty::max()
        assert!(all.iter().any(|(_, s)| s.at_the_cap > 0));
        // and the cap BOUND: the node's figure was below its own uncapped LWMA figure at some height
        let binding: usize = all.iter().map(|(_, s)| s.binding).sum();
        assert!(binding > 0, "the cap never bound: {all:?}");
        assert!(all[6].1.saturated > 0, "{:?}", all[6].1);

        // The node's capped_rise against the lab's capped_step on the grid of the node's test 1.
        let mut parents: Vec<u64> = (1..=300).collect();
        parents.extend([599_999, 600_000, 600_001, 606_000, 1_000_000_000, (1 << 32) - 1, 1 << 32, (1 << 32) + 1, (1 << 63) - 1, 1 << 63, (1 << 63) + 1, u64::MAX - 1, u64::MAX]);
        let mut checked = 0;
        for p in parents {
            let bound = (u128::from(p) * 1_010 / 1_000).max(u128::from(p) + 1);
            let ws = [1, u128::from(p).saturating_sub(1), u128::from(p), u128::from(p) + 1, bound.saturating_sub(1), bound, bound + 1, u128::from(u64::MAX)];
            for w in ws.into_iter().filter_map(|w| u64::try_from(w).ok()).filter(|w| *w >= 1) {
                for floor in [1, 600_000] {
                    assert_eq!(capped_rise(p, w, AGC_DIFFICULTY_RISE_CAP_PERMILLE).max(floor), capped_step(p, w, 1_010, floor), "parent {p}, lwma {w}, floor {floor}");
                    checked += 1;
                }
            }
        }
        assert!(checked > 4_000, "{checked}");
    }
}
