//! Story 19.2f: lines F10 (the composition against the node's REAL difficulty window) and F13 (two views, reorgs across the anchor), on the
//! node's public `TargetDifficulties`. `[CANDIDATE]` `[SIMULATION]`; nothing here changes the node, and nothing clears I-9.
//!
//! ⭐ STORY 19.3 (D-857 (a), 2026-12-10): THE NODE NOW HAS THE 1.010 CAP (on its LWMA, not on ASERT). Nothing below reads the window's base as
//! an uncapped figure: F10's formula is ASERT plus the cap written here, the parent is the window's recorded target, and the window's own
//! base is read only to show the modifier comes after it; so this file needed no re-pointing, and every property stands as it was.
//! Before Story 19.3: THE NODE HAD NO ASERT, NO CAP AND NO LOOKUP OF BLOCK 1. The "node side" is: the parent's recorded target read out of the real window, the
//! headers' stamps and block 1, and the formula written here. It fixes what 19.3 must compute; it does not test 19.3's code. The ten-node
//! two-stamp reorg leg is owed to 19.3 and is not run here.

mod difficulty_lab {
    use agc_difficulty_lab::pass_lines_2f::*;
    use agc_difficulty_lab::*;
    use tari_common::configuration::Network;
    use tari_core::chain_storage::TargetDifficulties;
    use tari_core::consensus::BaseNodeConsensusManager;
    use tari_core::proof_of_work::{adjust_target, TargetDifficultyWindow};
    use tari_transaction_components::consensus::consensus_constants::{PowAlgorithmConstants, POW_BACKOFF_DISABLED};
    use tari_transaction_components::consensus::{ConsensusConstants, ConsensusConstantsBuilder};
    use tari_transaction_components::tari_proof_of_work::{Difficulty, PowAlgorithm};
    use tari_utilities::epoch_time::EpochTime;

    const ALGO: PowAlgorithm = PowAlgorithm::RandomXM;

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

    fn add(window: &mut TargetDifficulties, rules: &BaseNodeConsensusManager, height: usize, stamp: u64, target: u64) {
        window
            .add_back_parts(ALGO, EpochTime::from(stamp), Difficulty::from_u64(target).expect("target"), rules.consensus_constants(height as u64))
            .expect("add_back_parts");
    }

    /// The target the REAL window recorded for its newest block. The window has no accessor, so it is read from its `Debug` form: the
    /// newest entry is `(time, target, adjusted)`, the last of `target_difficulties`.
    fn recorded_parent(window: &TargetDifficultyWindow) -> u64 {
        let text = format!("{window:?}");
        let entries = &text[..text.find("], block_window").expect("the list of entries")];
        let target = entries.rsplit("Difficulty(").nth(1).expect("the newest entry's target");
        target[..target.find(')').expect("closed")].parse().expect("a number")
    }

    /// THE formula, written here: `max(floor, min(asert, max(parent * 1010 / 1000, parent + 1)))` in `u128`, ASERT on `(anchor_target,
    /// anchor_stamp)` at `anchor_height`, read at the parent's height and stamp.
    #[allow(clippy::too_many_arguments)]
    fn formula(parent_target: u64, parent_height: usize, parent_stamp: u64, anchor_height: usize, anchor_stamp: u64, anchor_target: u64, floor: u64) -> (u64, u64) {
        let ahead = 60 * (parent_height - anchor_height) as i128 - (i128::from(parent_stamp) - i128::from(anchor_stamp));
        let asert = asert_difficulty(anchor_target, ahead, 14_400, floor, u64::MAX);
        let p = u128::from(parent_target);
        let bound = (p * 1_010 / 1_000).max(p + 1);
        (u64::try_from(u128::from(asert).min(bound).max(u128::from(floor))).expect("at most asert or the floor"), asert)
    }

    // ------------------------------------------------------------ F10: the composition against the node's real window

    #[derive(Default, Debug)]
    struct Seen {
        compared: usize,
        differences: usize,
        first_difference: Option<String>,
        /// Heights where the cap held the target under ASERT's figure.
        binding: usize,
        saturated: usize,
        parent_at_max: usize,
        /// Heights where applying the modifier BEFORE the cap would give another figure than the cap before the modifier.
        order_matters: usize,
    }

    struct Walk {
        rules: BaseNodeConsensusManager,
        targets: TargetDifficulties,
        ch: Chain,
        fed: usize,
        /// The lab's synthetic anchor once the chain is settled; otherwise block 1.
        settled_anchor: Option<usize>,
        seen: Seen,
    }

    impl Walk {
        fn new(rules: BaseNodeConsensusManager, c: Constants) -> Walk {
            let targets = TargetDifficulties::new(&rules, 1).expect("windows");
            let mut w = Walk { rules, targets, ch: Chain::new(c, GENESIS_STAMP, GENESIS_STAMP as f64, 11), fed: 0, settled_anchor: None, seen: Seen::default() };
            w.catch_up();
            w
        }

        fn catch_up(&mut self) {
            while self.fed < self.ch.stamps().len() {
                add(&mut self.targets, &self.rules, self.fed, self.ch.stamps()[self.fed], self.ch.difficulties()[self.fed]);
                self.fed += 1;
            }
        }

        fn compare(&mut self) {
            let height = self.fed - 1;
            let k = self.rules.consensus_constants(height as u64 + 1);
            let (min, max) = (k.min_pow_difficulty(ALGO), k.max_pow_difficulty(ALGO));
            let window = self.targets.get(ALGO).expect("window").clone();
            assert_eq!(window.next_modifier(), 1, "the backoff is off");
            let floor = min.as_u64();
            let parent = recorded_parent(&window);
            assert_eq!(parent, self.ch.difficulties()[height], "height {height}: what the window recorded");
            let stamps = self.ch.stamps();
            let want = if height == 0 {
                (floor, floor)
            } else {
                let (at, d0) = match self.settled_anchor {
                    Some(i) => (i, self.ch.difficulties()[i]),
                    None => (1, floor),
                };
                formula(parent, height, stamps[height], at, stamps[at], d0, floor)
            };
            let (want, asert) = want;
            let lab = self.ch.next_difficulty();
            self.seen.compared += 1;
            if lab != want {
                self.seen.differences += 1;
                self.seen.first_difference.get_or_insert_with(|| format!("height {height}: lab {lab}, node {want} (asert {asert}, parent {parent})"));
            }
            self.seen.binding += usize::from(want < asert);
            self.seen.saturated += usize::from(want == Difficulty::max().as_u64());
            self.seen.parent_at_max += usize::from(parent == u64::MAX);
            if height > 0 {
                assert_eq!(capped_step(parent, asert, 1_010, floor), want, "height {height}: the lab's pure function");
            }
            // the node composes the capped figure, THEN the modifier
            let capped = Difficulty::from_u64(want).expect("a target");
            let base = window.calculate_pair(min, max).base;
            let mut order = false;
            for m in F10_MODIFIERS {
                let mut w = window.clone();
                w.set_next_modifier(m);
                let pair = w.calculate_pair(min, max);
                assert_eq!(pair.base, base, "height {height}, modifier {m}");
                assert_eq!(pair.adjusted, adjust_target(base, m, min, max), "height {height}, modifier {m}");
                let composed = adjust_target(capped, m, min, max);
                assert_eq!(composed.as_u64(), want.saturating_mul(m).clamp(floor, max.as_u64()), "height {height}, modifier {m}");
                order |= m > 1 && height > 0 && capped_step(parent, asert.saturating_mul(m), 1_010, floor) != composed.as_u64();
            }
            self.seen.order_matters += usize::from(order);
        }

        fn settle(&mut self, hashrate: f64) {
            self.ch.settle(hashrate, self.ch.c.window + 1);
            self.settled_anchor = Some(self.ch.stamps().len() - 1);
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

        /// Stamps standing still: every block stamped median + 1.
        fn still(&mut self, n: usize, hashrate: f64) {
            for _ in 0..n {
                self.compare();
                let f = self.ch.find(hashrate, [Miner::all(Want::MedianPlusOne), Miner::NONE], Solve::Exact);
                self.ch.publish(f.d[0], f.stamp[0]);
                self.catch_up();
            }
        }
    }

    /// Line L10's six scripted chains and one of stamps standing still.
    fn scripts() -> Vec<(&'static str, usize, Seen)> {
        let c = with_rule(CANDIDATE);
        let main = || Walk::new(mainnet_rules(), c);
        let n = F10_MIN_BLOCKS;
        let mut out = vec![];

        let mut w = main();
        w.settle(1e5);
        w.mine(n, 1e5, Solve::Random);
        out.push(("steady state", n, w.seen));

        let mut w = main();
        w.settle(1e5);
        w.mine(n, 1e8, Solve::Random);
        out.push(("a 1,000x join", n, w.seen));

        let mut w = main();
        w.settle(1e5);
        w.pool(700, 1e7);
        w.mine(n - 700, 1e5, Solve::Exact);
        out.push(("a 99 % pool at median + 1 for 700 blocks", n, w.seen));

        let mut w = main();
        w.settle(1e5);
        w.mine(1_000, 1e5, Solve::Random);
        w.ch.clock += 1_440.0 * 60.0;
        w.mine(n - 1_000, 1e5, Solve::Random);
        out.push(("a stall of 1,440 blocks", n, w.seen));

        let mut w = main();
        w.mine(n, 1e8, Solve::Random);
        out.push(("a floor launch", n, w.seen));

        let mut tiny = c;
        tiny.min_difficulty = 1;
        let mut w = Walk::new(tiny_floor_rules(), tiny);
        w.settle(0.5);
        w.mine(n, 5.0, Solve::Random);
        out.push(("a parent under 100 on a floor of 1", n, w.seen));

        let mut w = main();
        w.still(F10_STILL_BLOCKS, 1e7);
        out.push(("stamps standing still", F10_STILL_BLOCKS, w.seen));
        out
    }

    #[test]
    fn story_19_2f_f10_the_candidate_equals_the_formula_on_the_nodes_window() {
        assert_eq!(Difficulty::max().as_u64(), u64::MAX);
        let all = ConsensusConstants::mainnet();
        assert!(!all.is_empty());
        for k in all {
            assert_eq!(k.max_pow_difficulty(ALGO), Difficulty::max());
        }
        let all = scripts();
        assert_eq!(all.len(), 7);
        for (name, n, seen) in &all {
            println!("{name}: {seen:?}");
            assert!(seen.compared >= *n, "{name}: {}", seen.compared);
            assert_eq!(seen.differences, 0, "{name}: {:?}", seen.first_difference);
        }
        // the scripts bite
        assert!(all.iter().any(|(_, _, s)| s.binding > 0), "the cap never bound");
        assert!(all.iter().any(|(_, _, s)| s.order_matters > 0), "the modifier's place never mattered");
        let still = &all[6].2;
        assert!(still.saturated > 0 && still.parent_at_max > 0, "{still:?}");
    }

    // ------------------------------------------------------------ F13: two views, reorgs across the anchor

    struct Rng2(Rng);
    impl Rng2 {
        fn below(&mut self, n: u64) -> u64 {
            self.0.next_u64() % n
        }
    }

    #[derive(Clone)]
    struct Header {
        stamp: u64,
        target: u64,
    }

    /// One node: its chain, its clock, its window grown block by block and the anchor it keeps in memory (block 1's stamp).
    #[derive(Clone)]
    struct Node {
        chain: Vec<Header>,
        window: TargetDifficulties,
        anchor: Option<u64>,
        clock: u64,
    }

    /// The one function both views compute with. Returns the next target.
    fn next_from(window: &TargetDifficulties, rules: &BaseNodeConsensusManager, height: usize, parent_stamp: u64, block_one: Option<u64>) -> u64 {
        let floor = rules.consensus_constants(height as u64 + 1).min_pow_difficulty(ALGO).as_u64();
        match block_one {
            None => floor,
            Some(anchor) => formula(recorded_parent(window.get(ALGO).expect("window")), height, parent_stamp, 1, anchor, floor, floor).0,
        }
    }

    fn median_of_last_11(chain: &[Header]) -> u64 {
        let mut v: Vec<u64> = chain[chain.len().saturating_sub(11)..].iter().map(|h| h.stamp).collect();
        v.sort_unstable();
        let n = v.len();
        if n % 2 == 1 {
            v[n / 2]
        } else {
            (v[n / 2 - 1] + v[n / 2]) / 2
        }
    }

    impl Node {
        fn genesis(rules: &BaseNodeConsensusManager) -> Node {
            let genesis = Header { stamp: GENESIS_STAMP, target: Difficulty::min().as_u64() };
            let mut window = TargetDifficulties::new(rules, 1).expect("windows");
            add(&mut window, rules, 0, genesis.stamp, genesis.target);
            Node { chain: vec![genesis], window, anchor: None, clock: GENESIS_STAMP }
        }

        fn height(&self) -> usize {
            self.chain.len() - 1
        }

        fn next(&self, rules: &BaseNodeConsensusManager) -> u64 {
            next_from(&self.window, rules, self.height(), self.chain[self.height()].stamp, self.anchor)
        }

        fn window_to(chain: &[Header], rules: &BaseNodeConsensusManager) -> TargetDifficulties {
            let height = chain.len() - 1;
            let mut window = TargetDifficulties::new(rules, height as u64 + 1).expect("windows");
            for i in height.saturating_sub(90)..=height {
                add(&mut window, rules, i, chain[i].stamp, chain[i].target);
            }
            window
        }

        /// Drops every block above `height`: the window is built again from the headers that remain, and the anchor is forgotten with block 1.
        fn rewind_to(&mut self, height: usize, rules: &BaseNodeConsensusManager) {
            self.chain.truncate(height + 1);
            self.window = Node::window_to(&self.chain, rules);
            if height == 0 {
                self.anchor = None;
            }
        }

        /// Everything read again from the headers: a new window fed the last 91 and block 1's header.
        fn rebuilt(&self, rules: &BaseNodeConsensusManager) -> u64 {
            let window = Node::window_to(&self.chain, rules);
            next_from(&window, rules, self.height(), self.chain[self.height()].stamp, self.chain.get(1).map(|h| h.stamp))
        }

        fn append(&mut self, rules: &BaseNodeConsensusManager, h: Header) {
            // the header rule: above the median of the last 11, at most 240 s past this node's clock
            assert!(h.stamp > median_of_last_11(&self.chain) && h.stamp <= self.clock + 240, "an invalid stamp");
            add(&mut self.window, rules, self.chain.len(), h.stamp, h.target);
            if self.chain.len() == 1 {
                self.anchor = Some(h.stamp);
            }
            self.chain.push(h);
        }

        fn mine(&mut self, rules: &BaseNodeConsensusManager, hashrate: u64, rng: &mut Rng2) {
            let target = self.next(rules);
            self.clock += (target / hashrate.max(1)).min(3_600) * rng.below(200) / 100;
            let low = median_of_last_11(&self.chain) + 1;
            // many limit stamps and quick solves can leave no valid stamp yet: the miner waits for the clock
            self.clock = self.clock.max(low.saturating_sub(240));
            let high = self.clock + 240;
            let stamp = match rng.below(10) {
                0 => low,
                1 => high,
                2 => low + rng.below(high - low + 1),
                _ => self.clock.clamp(low, high),
            };
            self.append(rules, Header { stamp, target });
        }

        fn work_above(&self, height: usize) -> u128 {
            self.chain[height + 1..].iter().map(|h| u128::from(h.target)).sum()
        }
    }

    #[derive(Debug, Default)]
    struct TwoViews {
        forks: usize,
        reorg_depth_min: usize,
        reorg_depth_max: usize,
        heights_compared: usize,
        rebuilt_compared: usize,
        differences: usize,
        /// Reorgs on a chain under 1,440 blocks long.
        short_chain_forks: usize,
        /// Of those, reorgs that put another block 1 (another anchor stamp) in place.
        replaced_block_one: usize,
        /// Heights after such a reorg where the OLD anchor would have given another target.
        old_anchor_would_differ: usize,
    }

    /// `da` blocks on one side and `db` on the other from `common`'s tip; the lighter side rewinds and applies the heavier. Returns the node
    /// that followed.
    fn fork(common: &Node, da: usize, db: usize, rules: &BaseNodeConsensusManager, rng: &mut Rng2, out: &mut TwoViews, check_replay: bool) -> Node {
        let at = common.height();
        let (mut a, mut b) = (common.clone(), common.clone());
        let (ha, hb) = (100_000 * (1 + rng.below(100)), 100_000 * (1 + rng.below(100)));
        for _ in 0..da {
            a.mine(rules, ha, rng);
        }
        for _ in 0..db {
            b.mine(rules, hb, rng);
        }
        // fork choice by cumulative work
        let a_wins = a.work_above(at) >= b.work_above(at);
        let (winner, mut follower, loser_depth) = if a_wins { (a, b, db) } else { (b, a, da) };
        assert!(loser_depth <= F13_MAX_DEPTH);
        let old_anchor = follower.anchor;
        follower.rewind_to(at, rules);
        // the delay moves only this node's clock
        follower.clock = winner.clock + rng.below(F13_MAX_DELAY_SECS + 1);
        let replaced = at == 0 && old_anchor != winner.anchor;
        for h in &winner.chain[at + 1..] {
            let mine = follower.next(rules);
            out.differences += usize::from(mine != h.target);
            out.heights_compared += 1;
            out.differences += usize::from(follower.rebuilt(rules) != mine);
            out.rebuilt_compared += 1;
            if replaced && follower.height() >= 1 {
                out.old_anchor_would_differ += usize::from(next_from(&follower.window, rules, follower.height(), follower.chain[follower.height()].stamp, old_anchor) != mine);
            }
            follower.append(rules, h.clone());
        }
        // both hold the same chain: the same next target, grown or rebuilt
        let next = winner.next(rules);
        out.differences += usize::from(follower.next(rules) != next);
        out.differences += usize::from(follower.rebuilt(rules) != next);
        out.differences += usize::from(winner.rebuilt(rules) != next);
        if check_replay {
            // the whole chain replayed from the genesis
            let mut replayed = Node::genesis(rules);
            replayed.clock = u64::MAX - 240;
            for h in &follower.chain[1..] {
                replayed.append(rules, h.clone());
            }
            out.differences += usize::from(replayed.next(rules) != next);
        }
        out.forks += 1;
        out.reorg_depth_min = out.reorg_depth_min.min(loser_depth);
        out.reorg_depth_max = out.reorg_depth_max.max(loser_depth);
        out.short_chain_forks += usize::from(follower.chain.len() <= F13_SHORT_CHAIN);
        out.replaced_block_one += usize::from(replaced);
        follower.clock = follower.clock.max(winner.clock);
        follower
    }

    fn two_views() -> TwoViews {
        let rules = mainnet_rules();
        let mut rng = Rng2(Rng(0x19_2f));
        let mut out = TwoViews { reorg_depth_min: usize::MAX, ..Default::default() };

        // a long common history with the hashrate moving, then forks of depths 1 to 1,440
        let mut common = Node::genesis(&rules);
        for i in 0..2_000 {
            let hashrate = 100_000 * (1 + (i / 200) % 5 * 20);
            common.mine(&rules, hashrate, &mut rng);
        }
        for i in 0..F13_MIN_FORKS + 10 {
            let mut depth = || {
                let top = 1u64 << rng.below(11);
                (1 + rng.below(top)).min(F13_MAX_DEPTH as u64) as usize
            };
            let (da, db) = match i % 100 {
                0 => (1, 1),
                50 => (F13_MAX_DEPTH, F13_MAX_DEPTH),
                _ => (depth(), depth()),
            };
            common = fork(&common, da, db, &rules, &mut rng, &mut out, i % 100 == 0);
        }

        // reorgs across the anchor: short chains, two thirds of the forks at the genesis (block 1 replaced)
        for i in 0..600u64 {
            let at = if i % 3 == 2 { 1 + rng.below(1_000) as usize } else { 0 };
            let mut common = Node::genesis(&rules);
            let hashrate = 100_000 * (1 + rng.below(100));
            for _ in 0..at {
                common.mine(&rules, hashrate, &mut rng);
            }
            let room = (F13_SHORT_CHAIN - 1 - at) as u64;
            let (da, db) = (1 + rng.below(room.min(400)) as usize, 1 + rng.below(room.min(400)) as usize);
            fork(&common, da, db, &rules, &mut rng, &mut out, i % 100 == 0);
        }
        out
    }

    #[test]
    fn story_19_2f_f13_two_views_and_reorgs_across_the_anchor() {
        let seen = two_views();
        println!("{seen:?}");
        assert!(seen.forks >= F13_MIN_FORKS);
        assert_eq!((seen.reorg_depth_min, seen.reorg_depth_max), (1, F13_MAX_DEPTH));
        assert!(seen.short_chain_forks >= F13_MIN_FORKS_ACROSS_THE_ANCHOR, "{seen:?}");
        assert!(seen.replaced_block_one >= F13_MIN_FORKS_ACROSS_THE_ANCHOR, "{seen:?}");
        // the test bites: a node that kept the old anchor would have disagreed
        assert!(seen.old_anchor_would_differ > 0, "{seen:?}");
        assert_eq!(seen.differences, 0, "{seen:?}");
    }
}
