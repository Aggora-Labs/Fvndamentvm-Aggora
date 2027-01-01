//! A stamp may be at most the future-time limit below the highest of its last 11 parents: what the rule does in the laboratory.
//!   cd bench/difficulty_lab && cargo +1.95.0 test --release --no-default-features stamp_rule_

mod difficulty_lab {
    use agc_difficulty_lab::stamp_rule::*;
    use tari_core::proof_of_work::{capped_rise, lwma_diff::LinearWeightedMovingAverage};
    use tari_transaction_components::consensus::{consensus_constants::AGC_DIFFICULTY_RISE_CAP_PERMILLE, ConsensusConstants};
    use tari_transaction_components::tari_proof_of_work::{Difficulty, DifficultyAdjustment, PowAlgorithm};
    use tari_utilities::epoch_time::EpochTime;

    /// The rule proposed: the limit a stamp may run ahead of the clock is also the limit it may go back.
    const PROPOSED: Rule = Rule::High11(FTL);
    const RULES: [Rule; 5] = [Rule::Today, Rule::Parent(0), Rule::Parent(60), Rule::Parent(240), PROPOSED];

    /// Blocks a miner with `share` of 1 MH/s makes alone in `hours` with `play`.
    fn blocks_in(play: &Play, rule: Rule, share: f64, hours: f64) -> u64 {
        let mut c = Chain::settled(1e6, rule);
        let mut p = Player::new(play);
        let end = c.clock + hours * 3600.0;
        let mut n = 0;
        loop {
            let d = c.next_target();
            c.clock += d as f64 / (1e6 * share);
            if c.clock > end {
                return n;
            }
            let s = p.stamp(&c);
            c.push(s, d);
            n += 1;
        }
    }

    /// The fast copy is the node's rule: its constants, its LWMA with the rise cap, at every height of random plays under every stamp rule.
    #[test]
    fn stamp_rule_the_fast_copy_equals_the_nodes_rule_at_every_height() {
        let c = &ConsensusConstants::mainnet()[0];
        let algo = PowAlgorithm::RandomXM;
        assert_eq!((c.pow_target_block_interval(algo), c.difficulty_block_window() as usize), (T, N));
        assert_eq!((c.future_time_limit_seconds(), c.median_timestamp_count()), (FTL, MEDIAN));
        assert_eq!(c.min_pow_difficulty(algo).as_u64(), FLOOR);
        let mut r = Rng(1);
        let mut compared = 0;
        for i in 0..60 {
            let play = if i < 3 { [known_warp(), hold_then_ramp(4000), always_low()][i].clone() } else { random_play(&mut r) };
            let mut chain = Chain::settled(1e6, RULES[i % RULES.len()]);
            let mut lwma = LinearWeightedMovingAverage::new(N, T).unwrap();
            let add = |l: &mut LinearWeightedMovingAverage, s: u64, d: u64| {
                let d = Difficulty::from_u64(d).unwrap();
                l.add_back(EpochTime::from(s), d, d);
            };
            for (s, d) in chain.s.iter().zip(&chain.d) {
                add(&mut lwma, *s, *d);
            }
            let mut p = Player::new(&play);
            for _ in 0..400 {
                let d = chain.next_target();
                let raw = lwma.get_difficulty().unwrap().as_u64();
                let node = capped_rise(*chain.d.last().unwrap(), raw, AGC_DIFFICULTY_RISE_CAP_PERMILLE).max(FLOOR);
                assert_eq!(d, node, "{play:?}");
                chain.clock += r.exp() * d as f64 / 6e5;
                let s = p.stamp(&chain);
                chain.push(s, d);
                add(&mut lwma, s, d);
                compared += 1;
            }
        }
        assert_eq!(compared, 24_000);
    }

    /// The warp: six stamps in every eleven at the lowest legal one, the others on a ramp of 360 s. 48 hours hold 2,880 blocks on schedule.
    #[test]
    fn stamp_rule_a_majority_that_ramps_its_stamps_makes_no_more_blocks_than_the_schedule() {
        let today = blocks_in(&known_warp(), Rule::Today, 0.51, 48.0);
        assert!(today > 30 * 2_880, "without the rule the warp works: {today} blocks");
        let n = blocks_in(&known_warp(), PROPOSED, 0.51, 48.0);
        assert!(n <= 2_880 * 11 / 10, "{n} blocks against a schedule of 2,880");
    }

    /// Why the window of 11 is enough: no block is ever stamped more than the limit below ANY earlier block, near or far. A rule on the parent
    /// alone does not give this: from one high stamp a miner steps down five times.
    #[test]
    fn stamp_rule_no_stamp_is_ever_far_below_any_earlier_one() {
        let mut r = Rng(2);
        let mut deepest = [0u64; 2];
        for i in 0..4_000 {
            for (k, rule) in [PROPOSED, Rule::Parent(FTL)].into_iter().enumerate() {
                let play = random_play(&mut r);
                let mut c = Chain::settled(1e6, rule);
                let mut p = Player::new(&play);
                for _ in 0..200 {
                    c.clock += r.exp() * 60.0;
                    // half of the runs have no play at all: any legal stamp
                    let (low, room) = (c.low(), c.limit().saturating_sub(c.low()).min(3 * r.below(900)));
                    let s = if i % 2 == 0 { p.stamp(&c) } else { low + r.below(room + 1) };
                    deepest[k] = deepest[k].max(c.top.last().unwrap().saturating_sub(s));
                    c.push(s, FLOOR);
                }
            }
        }
        assert!(deepest[0] <= FTL, "{} s below an earlier stamp", deepest[0]);
        assert!(deepest[1] > 2 * FTL, "the parent rule lets a chain go back further: {} s", deepest[1]);
    }

    /// Why the limit is the future-time limit: whatever stamps an attacker chooses, a miner whose own clock accepted the parents is never
    /// refused by this rule for stamping that clock. One second less, and it can be.
    #[test]
    fn stamp_rule_a_miners_own_clock_is_never_too_low_by_this_rule() {
        let refused = |limit: u64| {
            let mut r = Rng(3);
            let mut refused = 0;
            for _ in 0..2_000 {
                let mut c = Chain::settled(1e6, Rule::High11(limit));
                for _ in 0..30 {
                    c.clock += r.below(40) as f64;
                    let floor = c.s[c.s.len() - MEDIAN..].iter().max().unwrap() - limit;
                    refused += u32::from((c.clock as u64) < floor);
                    // a second in which no stamp is legal at all (the median is at the limit) makes no block
                    if c.low() > c.limit() {
                        continue;
                    }
                    let s = if r.below(2) == 0 { c.limit() } else { c.low() + r.below(c.limit() - c.low() + 1) };
                    c.push(s, FLOOR);
                }
            }
            refused
        };
        assert_eq!(refused(FTL), 0);
        assert!(refused(FTL - 1) > 0);
        assert!(refused(60) > 1_000);
    }

    /// What the rule leaves, pinned so that nobody believes it is gone: a majority that holds its stamps down for about 4,000 s and then climbs
    /// 360 s a block still beats the schedule, by less than a third. Stamps that may never fall leave most of it too.
    #[test]
    fn stamp_rule_what_is_left_holding_the_stamps_down_and_climbing() {
        for (rule, least) in [(PROPOSED, 46.0), (Rule::Parent(0), 48.0)] {
            let mean = mean_block_time(&hold_then_ramp(4_000), rule, 1e6, 0.6, 20_000, None);
            assert!(mean > least && mean < 55.0, "{rule:?}: {mean:.2} s a block");
        }
    }
}
