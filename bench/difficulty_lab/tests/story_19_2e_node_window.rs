//! Story 19.2e: the laboratory against the node's REAL difficulty window, reached through the public `TargetDifficulties` (the node's
//! `TargetDifficultyWindow` itself has a `pub(crate)` constructor). T1b (the stop-rule gate), line L10 and line L13. `[CANDIDATE]`
//! `[SIMULATION]`; nothing here changes the node, and nothing clears I-9.
//!
//! ⭐ STORY 19.3 (D-857 (a), 2026-12-10) RE-POINTED THIS FILE. The node's window now holds the 1.010 rise cap, so its `base` is already
//! capped. Where a test here needs the UNCAPPED figure (the LWMA's own, which L10's node-side form caps) it reads the node's real
//! `LinearWeightedMovingAverage::get_difficulty()` fed the same entries (`Mirror`), clamped as the window clamped it before the cap. Every
//! property is kept: the lab reaches the node's real LWMA (T1b), the cap binds somewhere, the one-step floor was needed, the modifier's place
//! changes the figure, and the two views agree across a reorg. The node's own capped base is now also compared, for 1,010, with the lab.

mod difficulty_lab {
    use agc_difficulty_lab::pass_lines_2e::*;
    use agc_difficulty_lab::*;
    use tari_common::configuration::Network;
    use tari_core::chain_storage::TargetDifficulties;
    use tari_core::consensus::BaseNodeConsensusManager;
    use tari_core::proof_of_work::{adjust_target, capped_rise, lwma_diff::LinearWeightedMovingAverage};
    use tari_transaction_components::tari_proof_of_work::DifficultyAdjustment;
    use tari_transaction_components::consensus::consensus_constants::{PowAlgorithmConstants, POW_BACKOFF_DISABLED};
    use tari_transaction_components::consensus::{ConsensusConstants, ConsensusConstantsBuilder};
    use tari_transaction_components::tari_proof_of_work::{Difficulty, PowAlgorithm};
    use tari_utilities::epoch_time::EpochTime;

    const ALGO: PowAlgorithm = PowAlgorithm::RandomXM;

    /// Appends entry `i` of the lab chain (genesis is 0) to the node's windows, as header sync does.
    fn feed(targets: &mut TargetDifficulties, rules: &BaseNodeConsensusManager, ch: &Chain, i: usize) {
        let d = Difficulty::from_u64(ch.difficulties()[i]).expect("a recorded target");
        targets.add_back_parts(ALGO, EpochTime::from(ch.stamps()[i]), d, rules.consensus_constants(i as u64)).expect("add_back_parts");
    }

    /// Story 19.3: the node's real LWMA (no rise cap) fed the same entries as the window, the adjusted target as `add_back_parts` makes
    /// it with the backoff off (`adjust_target(target, 1, min, max)` at the entry's height).
    struct Mirror(LinearWeightedMovingAverage);

    impl Mirror {
        fn new(rules: &BaseNodeConsensusManager) -> Mirror {
            let k = rules.consensus_constants(1);
            Mirror(LinearWeightedMovingAverage::new(k.difficulty_block_window() as usize, k.pow_target_block_interval(ALGO)).expect("an lwma"))
        }

        fn feed(&mut self, rules: &BaseNodeConsensusManager, ch: &Chain, i: usize) {
            let k = rules.consensus_constants(i as u64);
            let d = Difficulty::from_u64(ch.difficulties()[i]).expect("a recorded target");
            let adjusted = adjust_target(d, 1, k.min_pow_difficulty(ALGO), k.max_pow_difficulty(ALGO));
            self.0.add_back(EpochTime::from(ch.stamps()[i]), d, adjusted);
        }

        /// The window's base as it was before Story 19.3: `clamp(lwma, min, max)`.
        fn uncapped_base(&self, rules: &BaseNodeConsensusManager, height: u64) -> u64 {
            let k = rules.consensus_constants(height + 1);
            let (min, max) = (k.min_pow_difficulty(ALGO), k.max_pow_difficulty(ALGO));
            self.0.get_difficulty().unwrap_or(min).max(min).min(max).as_u64()
        }
    }

    /// The node's own base target for the block after height `height`.
    fn node_base(targets: &TargetDifficulties, rules: &BaseNodeConsensusManager, height: u64) -> u64 {
        let k = rules.consensus_constants(height + 1);
        targets.get(ALGO).expect("window").calculate_pair(k.min_pow_difficulty(ALGO), k.max_pow_difficulty(ALGO)).base.as_u64()
    }

    /// T1b, THE STOP-RULE GATE: if this fails, no candidate figure may be published.
    #[test]
    fn story_19_2e_the_lab_reaches_the_nodes_real_window() {
        let rules = BaseNodeConsensusManager::builder(Network::MainNet).build().expect("MainNet rules");
        let mut targets = TargetDifficulties::new(&rules, 1).expect("windows");
        let mut mirror = Mirror::new(&rules);
        let mut ch = Chain::new(Constants::mainnet(), GENESIS_STAMP, GENESIS_STAMP as f64, 7);
        feed(&mut targets, &rules, &ch, 0);
        mirror.feed(&rules, &ch, 0);
        let mut seen = std::collections::BTreeSet::new();
        let mut binding = 0;
        for height in 0..=100u64 {
            // Story 19.3: the lab's r0 is the node's real LWMA (uncapped); the node's window is that figure under the rise cap.
            let (got, lab) = (mirror.uncapped_base(&rules, height), ch.node_difficulty());
            assert_eq!(got, lab, "height {height}: the node's real LWMA against the lab's");
            assert_eq!(ch.next_difficulty(), lab, "height {height}: r0 is the node's LWMA");
            let parent = *ch.difficulties().last().expect("genesis");
            let min = rules.consensus_constants(height + 1).min_pow_difficulty(ALGO).as_u64();
            let capped = node_base(&targets, &rules, height);
            assert_eq!(capped, capped_step(parent, lab, 1_010, min), "height {height}: the node's window is the lab's capped step");
            binding += usize::from(capped < lab);
            seen.insert(got);
            if height < 100 {
                ch.mine(1e8, Solve::Random, Stamp::True);
                feed(&mut targets, &rules, &ch, ch.stamps().len() - 1);
                mirror.feed(&rules, &ch, ch.stamps().len() - 1);
            }
        }
        assert!(binding > 0, "the cap bound on the 1e8 launch");
        // the script is not trivial: the difficulty moved
        assert!(seen.len() > 50, "{}", seen.len());
        println!("101 heights, {} distinct targets: no difference", seen.len());
    }

    // ------------------------------------------------------------ L10: the cap against the node's real window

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

    /// The rule written on the node's side: the real window's base, the parent's recorded target, the history for the second bound.
    /// The arithmetic is L10's (b), written out here and not the lab's `capped_step`.
    fn on_the_node(rule: Rule, base: u64, diffs: &[u64], min: u64) -> u64 {
        let (permille, k) = match rule {
            Rule::RiseCap(permille) => (permille, None),
            Rule::CapLag(permille, k) => (permille, Some(k)),
            other => panic!("no node form for {}", other.name()),
        };
        let parent = u128::from(*diffs.last().expect("genesis"));
        let bound = (parent * u128::from(permille) / 1000).max(parent + 1);
        let mut next = u128::from(base).min(bound).max(u128::from(min));
        if let Some(k) = k {
            let earlier = match diffs.len().checked_sub(1_440) {
                Some(i) if i >= 1 => diffs[i],
                _ => min,
            };
            next = next.min(u128::from(earlier) * u128::from(k)).max(u128::from(min));
        }
        u64::try_from(next).expect("at most the base or the floor")
    }

    #[derive(Default, Debug)]
    struct Seen {
        compared: usize,
        differences: usize,
        first_difference: Option<String>,
        /// Heights where the cap held the target under the window's base.
        binding: usize,
        /// Heights where the parent was under 100 and the one-step floor alone let the target rise.
        one_step: usize,
        saturated: usize,
        /// Heights where applying the modifier BEFORE the cap would give another figure than the cap before the modifier (m = 2 or 32).
        order_matters: usize,
    }

    struct Walk {
        rules: BaseNodeConsensusManager,
        targets: TargetDifficulties,
        /// Story 19.3: the node's real LWMA beside the window, for the uncapped figure.
        mirror: Mirror,
        ch: Chain,
        fed: usize,
        seen: Seen,
    }

    impl Walk {
        fn new(rules: BaseNodeConsensusManager, c: Constants) -> Walk {
            let targets = TargetDifficulties::new(&rules, 1).expect("windows");
            let mirror = Mirror::new(&rules);
            let mut w = Walk { rules, targets, mirror, ch: Chain::new(c, GENESIS_STAMP, GENESIS_STAMP as f64, 11), fed: 0, seen: Seen::default() };
            w.catch_up();
            w
        }

        fn catch_up(&mut self) {
            while self.fed < self.ch.stamps().len() {
                feed(&mut self.targets, &self.rules, &self.ch, self.fed);
                self.mirror.feed(&self.rules, &self.ch, self.fed);
                self.fed += 1;
            }
        }

        /// Compares at the tip: the lab's next target against the node's window under the cap, and the modifiers on the real window.
        fn compare(&mut self) {
            let height = self.fed as u64 - 1;
            let k = self.rules.consensus_constants(height + 1);
            let (min, max) = (k.min_pow_difficulty(ALGO), k.max_pow_difficulty(ALGO));
            let window = self.targets.get(ALGO).expect("window").clone();
            assert_eq!(window.next_modifier(), 1, "the backoff is off");
            // Story 19.3: `base` is the UNCAPPED figure (the node's real LWMA, clamped); the node's window's own base is capped at 1,010.
            let base = Difficulty::from_u64(self.mirror.uncapped_base(&self.rules, height)).expect("a target");
            let node_capped = window.calculate_pair(min, max).base;
            let diffs = self.ch.difficulties();
            let parent = *diffs.last().expect("genesis");
            let want = on_the_node(self.ch.c.rule, base.as_u64(), diffs, min.as_u64());
            let lab = self.ch.next_difficulty();
            self.seen.compared += 1;
            if lab != want {
                self.seen.differences += 1;
                self.seen.first_difference.get_or_insert_with(|| format!("height {height}: lab {lab}, node {want} (base {base}, parent {parent})"));
            }
            self.seen.binding += usize::from(want < base.as_u64());
            self.seen.saturated += usize::from(want == u64::MAX);
            // Story 19.3: the node holds the 1,010 cap itself. Its window's base is the capped step of the uncapped figure, whatever rule
            // the lab runs; under the lab's 1,010 it is the lab's own next target.
            assert_eq!(
                node_capped.as_u64(),
                capped_step(parent, base.as_u64(), 1_010, min.as_u64()),
                "height {height}: the node's window is capped_step at 1,010"
            );
            assert_eq!(node_capped.as_u64(), capped_rise(parent, base.as_u64(), 1_010).max(min.as_u64()), "height {height}: capped_rise");
            if self.ch.c.rule == Rule::RiseCap(1_010) {
                assert_eq!(node_capped.as_u64(), lab, "height {height}: the node's own window against the lab's 1,010");
            }
            if let Rule::RiseCap(permille) = self.ch.c.rule {
                self.seen.one_step += usize::from(parent < 100 && want == parent + 1 && u128::from(parent) * u128::from(permille) / 1000 == u128::from(parent));
                assert_eq!(capped_step(parent, base.as_u64(), permille, min.as_u64()), want, "height {height}: the lab's pure function");
                let capped = Difficulty::from_u64(want).expect("a target");
                let mut order = false;
                for m in L10_MODIFIERS {
                    let mut w = window.clone();
                    w.set_next_modifier(m);
                    let pair = w.calculate_pair(min, max);
                    // the node composes its (capped) base, then the modifier: the cap's input does not depend on the modifier
                    assert_eq!(pair.base, node_capped, "height {height}, modifier {m}");
                    assert_eq!(pair.adjusted, adjust_target(node_capped, m, min, max), "height {height}, modifier {m}");
                    // the cap before the modifier: the capped base through the node's own function
                    let composed = adjust_target(capped, m, min, max);
                    let by_hand = want.saturating_mul(m).clamp(min.as_u64(), max.as_u64());
                    assert_eq!(composed.as_u64(), by_hand, "height {height}, modifier {m}");
                    if permille == 1_010 {
                        assert_eq!(pair.adjusted, composed, "height {height}, modifier {m}: the node's own adjusted is the cap, then the modifier");
                    }
                    // The pre-19.3 assertion, for EVERY rule the lab runs: where the lab's cap does not bind, the uncapped figure from the
                    // node's real LWMA, then the modifier, is the lab's cap, then the modifier; and where the node's 1,010 cap does not bind
                    // either, that is the node's own adjusted target.
                    if capped == base {
                        assert_eq!(adjust_target(base, m, min, max), composed, "height {height}, modifier {m}: where the lab's cap does not bind");
                        if node_capped == base {
                            assert_eq!(pair.adjusted, composed, "height {height}, modifier {m}: where neither cap binds, the node's own adjusted");
                        }
                    }
                    // the modifier BEFORE the cap: the uncapped figure times m, then capped
                    let modifier_first = adjust_target(base, m, min, max);
                    order |= m > 1 && capped_step(parent, modifier_first.as_u64(), permille, min.as_u64()) != composed.as_u64();
                }
                self.seen.order_matters += usize::from(order);
            }
        }

        fn settle(&mut self, hashrate: f64) {
            self.ch.settle(hashrate, self.ch.c.window + 1);
            self.catch_up();
        }

        /// `n` blocks, comparing before each one.
        fn mine(&mut self, n: usize, hashrate: f64, solve: Solve) {
            for _ in 0..n {
                self.compare();
                self.ch.mine(hashrate, solve, Stamp::True);
                self.catch_up();
            }
        }

        /// `n` blocks of a 99 % pool at median + 1 beside 1 % honest.
        fn pool(&mut self, n: usize, hashrate: f64) {
            for _ in 0..n {
                self.compare();
                self.ch.mine_two(hashrate, 990, Want::MedianPlusOne, Want::True, Solve::Exact);
                self.catch_up();
            }
        }
    }

    /// The six scripted chains, each at least `L10_MIN_BLOCKS` compared heights.
    fn scripts(rule: Rule) -> Vec<(&'static str, Seen)> {
        let c = with_rule(rule);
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
        out.push(("a stall of 1,440 blocks", w.seen));

        let mut w = main();
        w.mine(n, 1e8, Solve::Random);
        out.push(("a floor launch", w.seen));

        let mut tiny = c;
        tiny.min_difficulty = 1;
        let mut w = Walk::new(tiny_floor_rules(), tiny);
        w.settle(0.5);
        w.mine(n, 5.0, Solve::Random);
        out.push(("a parent under 100 on a floor of 1", w.seen));
        out
    }

    fn l10(rule: Rule) {
        let all = scripts(rule);
        assert_eq!(all.len(), 6);
        for (name, seen) in &all {
            println!("{} {name}: {seen:?}", rule.name());
            assert!(seen.compared >= L10_MIN_BLOCKS, "{name}: {}", seen.compared);
            assert_eq!(seen.differences, 0, "{} {name}: {:?}", rule.name(), seen.first_difference);
        }
        // the scripts bite: the cap bound somewhere, the one-step floor was needed, and the modifier's place changes the figure
        assert!(all.iter().any(|(_, s)| s.binding > 0));
        assert!(all.iter().any(|(_, s)| s.order_matters > 0));
        assert!(all.iter().any(|(_, s)| s.one_step > 0));
    }

    #[test]
    fn story_19_2e_l10_cap_1010_equals_the_nodes_window_under_the_cap() {
        l10(Rule::RiseCap(1_010));
    }

    #[test]
    fn story_19_2e_l10_cap_1012_equals_the_nodes_window_under_the_cap() {
        l10(Rule::RiseCap(1_012));
    }

    #[test]
    fn story_19_2e_l10_difficulty_max_is_u64_max_and_mainnets_maximum() {
        assert_eq!(Difficulty::max().as_u64(), u64::MAX);
        let all = ConsensusConstants::mainnet();
        assert!(!all.is_empty());
        for k in all {
            assert_eq!(k.max_pow_difficulty(ALGO), Difficulty::max());
        }
    }

    /// A CHECK, not a line, written after the first run: none of L10's six scripts reached `Difficulty::max()`, so this one drives the same
    /// comparison into it (a 99 % pool at median + 1 for 3,300 blocks).
    #[test]
    fn story_19_2e_the_cap_meets_the_nodes_window_at_difficulty_max() {
        for permille in [1_010, 1_012] {
            let mut w = Walk::new(mainnet_rules(), with_rule(Rule::RiseCap(permille)));
            w.settle(1e5);
            w.pool(3_300, 1e7);
            println!("cap_{permille} to difficulty max: {:?}", w.seen);
            assert!(w.seen.saturated > 0);
            assert_eq!(w.seen.differences, 0, "{:?}", w.seen.first_difference);
        }
    }

    // ------------------------------------------------------------ L13: two views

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

    /// One node: its chain, its clock and its window, grown block by block.
    #[derive(Clone)]
    struct Node {
        chain: Vec<Header>,
        targets: Vec<u64>,
        window: TargetDifficulties,
        clock: u64,
    }

    fn add(window: &mut TargetDifficulties, rules: &BaseNodeConsensusManager, height: usize, h: &Header) {
        window
            .add_back_parts(ALGO, EpochTime::from(h.stamp), Difficulty::from_u64(h.target).expect("target"), rules.consensus_constants(height as u64))
            .expect("add_back_parts");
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
        /// Story 19.3: `node_base` is now the node's CAPPED base (1,010). Every rule L13 runs caps at 1,010 first (`RiseCap(1_010)`,
        /// `CapLag(1_010, k)`), and a minimum taken twice with the same bound is the same minimum, so the figure is unchanged; the two views
        /// are still the node's real window, grown and rebuilt.
        fn next(&self, rule: Rule, rules: &BaseNodeConsensusManager) -> u64 {
            let height = self.chain.len() as u64 - 1;
            let min = rules.consensus_constants(height + 1).min_pow_difficulty(ALGO).as_u64();
            on_the_node(rule, node_base(&self.window, rules, height), &self.targets, min)
        }

        /// Drops every block above `height`. `TargetDifficulties` cannot remove an entry, so the window is built again from the headers
        /// that remain, as the node builds one for a block.
        fn rewind_to(&mut self, height: usize, rules: &BaseNodeConsensusManager) {
            self.chain.truncate(height + 1);
            self.targets.truncate(height + 1);
            self.window = TargetDifficulties::new(rules, height as u64 + 1).expect("windows");
            for i in height.saturating_sub(90)..=height {
                add(&mut self.window, rules, i, &self.chain[i]);
            }
        }

        /// The window as the node rebuilds it for a block (`agc_state`'s `target_for`): a new one fed the last 91 headers.
        /// The second bound's look-back is read again from the headers (the last 1,441 of them), not from the grown `targets`.
        fn rebuilt(&self, rule: Rule, rules: &BaseNodeConsensusManager) -> u64 {
            let height = self.chain.len() - 1;
            let mut window = TargetDifficulties::new(rules, height as u64 + 1).expect("windows");
            for i in height.saturating_sub(90)..=height {
                add(&mut window, rules, i, &self.chain[i]);
            }
            let min = rules.consensus_constants(height as u64 + 1).min_pow_difficulty(ALGO).as_u64();
            let history: Vec<u64> = self.chain[self.chain.len().saturating_sub(1_441)..].iter().map(|h| h.target).collect();
            on_the_node(rule, node_base(&window, rules, height as u64), &history, min)
        }

        fn append(&mut self, rules: &BaseNodeConsensusManager, h: Header) {
            // the header rule: above the median of the last 11, at most 240 s past this node's clock
            assert!(h.stamp > median_of_last_11(&self.chain) && h.stamp <= self.clock + 240, "an invalid stamp");
            add(&mut self.window, rules, self.chain.len(), &h);
            self.targets.push(h.target);
            self.chain.push(h);
        }

        /// Mines one block at `hashrate` on this node's tip with a stamp drawn within the median and the future limit.
        fn mine(&mut self, rule: Rule, rules: &BaseNodeConsensusManager, hashrate: u64, rng: &mut Rng2) {
            let target = self.next(rule, rules);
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
            self.targets[height + 1..].iter().map(|d| u128::from(*d)).sum()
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
    }

    fn two_views(rule: Rule) -> TwoViews {
        let rules = mainnet_rules();
        let mut rng = Rng2(Rng(0x19_2e));
        let genesis = Header { stamp: GENESIS_STAMP, target: Difficulty::min().as_u64() };
        let mut window = TargetDifficulties::new(&rules, 1).expect("windows");
        add(&mut window, &rules, 0, &genesis);
        let mut common = Node { targets: vec![genesis.target], chain: vec![genesis], window, clock: GENESIS_STAMP };
        // a common history longer than the second bound's look-back, with the hashrate moving
        for i in 0..2_000 {
            let hashrate = 100_000 * (1 + (i / 200) % 5 * 20);
            common.mine(rule, &rules, hashrate, &mut rng);
        }
        let mut out = TwoViews { reorg_depth_min: usize::MAX, ..Default::default() };
        for i in 0..L13_MIN_FORKS + 10 {
            let fork = common.chain.len() - 1;
            // depths 1 to 1,440: both ends forced, the rest spread over the orders of size
            let mut depth = || {
                let top = 1u64 << rng.below(11);
                (1 + rng.below(top)).min(L13_MAX_DEPTH as u64) as usize
            };
            let (da, db) = match i % 100 {
                0 => (1, 1),
                50 => (L13_MAX_DEPTH, L13_MAX_DEPTH),
                _ => (depth(), depth()),
            };
            let (mut a, mut b) = (common.clone(), common.clone());
            let (ha, hb) = (100_000 * (1 + rng.below(100)), 100_000 * (1 + rng.below(100)));
            for _ in 0..da {
                a.mine(rule, &rules, ha, &mut rng);
            }
            for _ in 0..db {
                b.mine(rule, &rules, hb, &mut rng);
            }
            // fork choice by cumulative work; the node that holds the losing branch rewinds to the fork and applies the winner's headers
            let a_wins = a.work_above(fork) >= b.work_above(fork);
            let (winner, mut follower, loser_depth) = if a_wins { (a, b, db) } else { (b, a, da) };
            assert!(loser_depth <= L13_MAX_DEPTH);
            assert_eq!(follower.chain.len() - 1 - fork, loser_depth);
            follower.rewind_to(fork, &rules);
            // the delay moves only this node's clock; no rule here reads the clock, so it changes no target
            follower.clock = winner.clock + rng.below(L13_MAX_DELAY_SECS + 1);
            for h in &winner.chain[fork + 1..] {
                // header validation on the follower's own window
                let mine = follower.next(rule, &rules);
                out.differences += usize::from(mine != h.target);
                out.heights_compared += 1;
                out.differences += usize::from(follower.rebuilt(rule, &rules) != mine);
                out.rebuilt_compared += 1;
                follower.append(&rules, h.clone());
            }
            // both hold the same chain: the same next target, grown or rebuilt
            let next = winner.next(rule, &rules);
            out.differences += usize::from(follower.next(rule, &rules) != next);
            out.differences += usize::from(follower.rebuilt(rule, &rules) != next);
            out.differences += usize::from(winner.rebuilt(rule, &rules) != next);
            // now and then, the whole chain replayed from the genesis
            if i % 100 == 0 {
                let mut window = TargetDifficulties::new(&rules, 1).expect("windows");
                for (n, h) in follower.chain.iter().enumerate() {
                    add(&mut window, &rules, n, h);
                }
                let replayed = Node { window, ..follower.clone() };
                out.differences += usize::from(replayed.next(rule, &rules) != next);
            }
            out.forks += 1;
            out.reorg_depth_min = out.reorg_depth_min.min(loser_depth);
            out.reorg_depth_max = out.reorg_depth_max.max(loser_depth);
            common = follower;
            common.clock = common.clock.max(winner.clock);
        }
        out
    }

    fn l13(rule: Rule) {
        let seen = two_views(rule);
        println!("{}: {seen:?}", rule.name());
        assert!(seen.forks >= L13_MIN_FORKS);
        assert_eq!((seen.reorg_depth_min, seen.reorg_depth_max), (1, L13_MAX_DEPTH));
        assert_eq!(seen.differences, 0, "{}: {seen:?}", rule.name());
    }

    #[test]
    fn story_19_2e_l13_two_views_cap_1010() {
        l13(Rule::RiseCap(1_010));
    }

    #[test]
    fn story_19_2e_l13_two_views_caplag_k2() {
        l13(Rule::CapLag(1_010, 2));
    }

    #[test]
    fn story_19_2e_l13_two_views_caplag_k4() {
        l13(Rule::CapLag(1_010, 4));
    }

    #[test]
    fn story_19_2e_l13_two_views_caplag_k16() {
        l13(Rule::CapLag(1_010, 16));
    }

    #[test]
    fn story_19_2e_l13_two_views_caplag_k64() {
        l13(Rule::CapLag(1_010, 64));
    }

    /// Not a line: the lab's second bound is the node-side arithmetic of L13, on a floor launch with a large join.
    #[test]
    fn story_19_2e_the_labs_second_bound_equals_the_node_side_form() {
        for k in [2u64, 64] {
            let mut w = Walk::new(mainnet_rules(), with_rule(Rule::CapLag(1_010, k)));
            w.mine(L10_MIN_BLOCKS, 1e8, Solve::Random);
            w.mine(500, 1e5, Solve::Exact);
            assert_eq!(w.seen.differences, 0, "k {k}: {:?}", w.seen.first_difference);
            assert!(w.seen.binding > 0);
        }
    }
}
