//! Story 19.2b (D-905): the candidate rules against the spec's three threshold groups. `[CANDIDATE]` `[SIMULATION]`.
//! Run: `cargo +1.95.0 test --release --no-default-features story_19_2b_`.
//! A rule that misses a threshold is a RESULT: its row is `#[ignore]`d with its figure, which a `story_19_2b_pinned_*` test holds.
//! No threshold is changed after a run.

mod difficulty_lab {
    use agc_difficulty_lab::*;

    // ------------------------------------------------------------ T1: the lab's own arithmetic

    #[test]
    fn story_19_2b_the_copy_at_cap_6_equals_the_nodes_lwma() {
        let node = Constants::mainnet();
        let mut ch = Chain::new(with_rule(Rule::Cap(6)), GENESIS_STAMP, GENESIS_STAMP as f64, 5);
        let mut draws = Rng(99);
        let (mut out_of_order, mut above_floor) = (0usize, 0usize);
        for height in 0..3_000 {
            assert_eq!(ch.next_difficulty(), ch.node_difficulty(), "height {height}");
            above_floor += usize::from(ch.node_difficulty() > node.min_difficulty);
            let hashrate = [2_000.0, 100_000.0, 5_000_000.0][(height / 200) % 3];
            let want = [Want::True, Want::Limit, Want::MedianPlusOne][(draws.next_u64() % 3) as usize];
            let before = ch.last_stamp();
            let f = ch.find(hashrate, [Miner::all(want), Miner::NONE], Solve::Random);
            out_of_order += usize::from(ch.publish(f.d[0], f.stamp[0]) <= before);
        }
        assert!(out_of_order > 100, "{out_of_order} out-of-order stamps: the chain does not test them");
        assert!(above_floor > 1_000, "{above_floor} heights above the floor");
    }

    #[test]
    fn story_19_2b_the_stamp_reading_solve_matches_the_integral() {
        let c = with_rule(Rule::StampGap(6));
        let (t, big_g) = (c.target_time, 6 * c.target_time);
        for (solve, drop, want, offset, seed) in [
            (Solve::Exact, 100.0, Want::True, 0, 1),
            (Solve::Exact, 100.0, Want::Limit, c.future_time_limit, 1),
            (Solve::Random, 100.0, Want::True, 0, 7),
            (Solve::Random, 1_000.0, Want::Limit, c.future_time_limit, 11),
            (Solve::Exact, 2.0, Want::True, 0, 1),
        ] {
            let mut ch = Chain::new(c, GENESIS_STAMP, GENESIS_STAMP as f64, seed);
            ch.settle(LAUNCH_HASHRATE, c.window + 1);
            ch.clock += 0.25; // a start inside a second
            let h = LAUNCH_HASHRATE / drop;
            let (start, parent, w) = (ch.clock, ch.last_stamp(), ch.next_difficulty());
            assert_eq!(w, LAUNCH_HASHRATE as u64 * t);
            let work = match solve {
                Solve::Exact => 1.0,
                Solve::Random => Rng(seed).exp(1.0),
            };
            let f = ch.find(h, [Miner::all(want), Miner::NONE], solve);
            // an independent integration in millisecond steps
            let step = 0.001;
            let mut sum = 0.0;
            let mut x = 0.0;
            while x < f.dt {
                let len = f64::min(step, f.dt - x);
                let stamp = (start + x + len / 2.0).floor() as u64 + offset;
                let g = stamp - parent;
                let d = if g <= big_g { w } else { (u128::from(w) * u128::from(big_g) / u128::from(g)).max(u128::from(c.min_difficulty)) as u64 };
                sum += h / d as f64 * len;
                x += len;
            }
            assert!((sum - work).abs() < 1e-3 * work.max(1.0), "drop {drop} {want:?} {solve:?}: integral {sum} against {work}, dt {}", f.dt);
            assert_eq!(f.stamp[0], ch.clock.floor() as u64 + offset);
            assert_eq!(f.d[0], stamp_discount(w, big_g, f.stamp[0] - parent, c.min_difficulty));
        }
        // a median-plus-one stamp has a small g: D = W and the closed form
        let mut ch = Chain::new(c, GENESIS_STAMP, GENESIS_STAMP as f64, 1);
        ch.settle(LAUNCH_HASHRATE, c.window + 1);
        let w = ch.next_difficulty();
        let f = ch.find(LAUNCH_HASHRATE / 100.0, [Miner::all(Want::MedianPlusOne), Miner::NONE], Solve::Exact);
        assert_eq!(f.d[0], w);
        assert!((f.dt - w as f64 / (LAUNCH_HASHRATE / 100.0)).abs() < 0.01, "dt {}", f.dt);
    }

    /// D-833's invariant under a raised cap (necessary, not sufficient: the 10 % row is measured by `..._makes_no_earlier_table_worse`).
    #[test]
    fn story_19_2b_the_raised_caps_keep_the_limit_plus_one_target_inside_the_cap() {
        let c = Constants::mainnet();
        for rule in RULES {
            if let Rule::Cap(ratio) = rule {
                assert!(c.future_time_limit + c.target_time <= ratio * c.target_time);
            }
        }
    }

    // ------------------------------------------------------------ T2: the three threshold groups

    /// THRESHOLDS 1 and 2 (the spec's "attack test"), every strategy, every cell, exact and five seeds: over schedule at most
    /// max(0, r0's on the same run) + 4, and the attacker's blocks per hash at most 1.02 x r0's.
    fn gains_no_blocks(rule: Rule) {
        let rows = judge(rule, &attacks_for(rule));
        let broken: Vec<&Judged> = rows.iter().filter(|r| !r.passes()).collect();
        for s in summarize(&rows) {
            println!("{} {s:?}", rule.name());
        }
        assert!(broken.is_empty(), "{}: {} of {} runs break the attack test; first: {}", rule.name(), broken.len(), rows.len(), broken[0].describe());
    }

    /// THRESHOLD (S1's own line, unchanged): at 1,000x and 10,000x with phases of 90 and 180 the longest outage is at most 24 h.
    fn resumes_within_24h(rule: Rule) {
        let mut late = vec![];
        for (drop, phase) in HELP_CELLS {
            let worst = help_cell(rule, drop, phase).iter().map(|h| h.longest_outage_secs()).fold(0.0, f64::max);
            println!("{} {drop}x {phase}: longest outage {:.2} h", rule.name(), worst / 3600.0);
            if worst > RESUME_WITHIN_SECS {
                late.push(format!("{drop}x {phase}: {:.2} h", worst / 3600.0));
            }
        }
        assert!(late.is_empty(), "{}: longest outage over 24 h in {late:?}", rule.name());
    }

    /// THRESHOLDS of the spec's "not worse than today" table, each against r0 on the same seed.
    fn makes_nothing_worse(rule: Rule) {
        let measured;
        let got = if rule == Rule::R0 {
            today()
        } else {
            measured = measure_earlier(rule);
            &measured
        };
        let worse = worse_than_today(got, today());
        for w in &worse {
            println!("{}: {w}", rule.name());
        }
        assert!(worse.is_empty(), "{}: {} lines worse than today; first: {}", rule.name(), worse.len(), worse[0]);
    }

    macro_rules! rule_tests {
        ($($rule:expr => $(#[$a:meta])* $attack:ident, $(#[$h:meta])* $help:ident, $(#[$w:meta])* $worse:ident;)*) => { $(
            #[test]
            $(#[$a])*
            fn $attack() { gains_no_blocks($rule); }
            #[test]
            $(#[$h])*
            fn $help() { resumes_within_24h($rule); }
            #[test]
            $(#[$w])*
            fn $worse() { makes_nothing_worse($rule); }
        )* };
    }

    rule_tests! {
        Rule::R0 =>
            story_19_2b_r0_on_purpose_gains_no_blocks_over_schedule,
            #[ignore = "RED: today: worst outages 135.10, 427.22, 1192.64, 4304.03 h against 24 h"]
            story_19_2b_r0_hop_1000x_and_10000x_resumes_within_24h,
            story_19_2b_r0_makes_no_earlier_table_worse;
        Rule::Cap(24) =>
            #[ignore = "RED: 408 of 786 runs break the attack test"]
            story_19_2b_r1_cap24_on_purpose_gains_no_blocks_over_schedule,
            #[ignore = "RED: worst outages 69.67, 181.07, 488.08, 1782.01 h against 24 h"]
            story_19_2b_r1_cap24_hop_1000x_and_10000x_resumes_within_24h,
            #[ignore = "RED: S2: mean 48.72 s at all three stalls (18.8 % off, line 11.0 %)"]
            story_19_2b_r1_cap24_makes_no_earlier_table_worse;
        Rule::Cap(60) =>
            #[ignore = "RED: 406 of 786 runs break the attack test"]
            story_19_2b_r1_cap60_on_purpose_gains_no_blocks_over_schedule,
            #[ignore = "RED: worst outages 63.96, 126.53, 367.92, 1150.78 h against 24 h"]
            story_19_2b_r1_cap60_hop_1000x_and_10000x_resumes_within_24h,
            #[ignore = "RED: S2: mean 36.66 s at all three stalls (38.9 % off, line 11.0 %)"]
            story_19_2b_r1_cap60_makes_no_earlier_table_worse;
        Rule::Eda =>
            #[ignore = "RED: 102 of 690 runs break the attack test"]
            story_19_2b_r2_eda_on_purpose_gains_no_blocks_over_schedule,
            #[ignore = "RED: worst outages 106.78, 198.49, 819.89, 1986.28 h against 24 h"]
            story_19_2b_r2_eda_hop_1000x_and_10000x_resumes_within_24h,
            story_19_2b_r2_eda_makes_no_earlier_table_worse;
        Rule::StampGap(6) =>
            #[ignore = "RED: 225 of 690 runs break the attack test"]
            story_19_2b_r3_g6_on_purpose_gains_no_blocks_over_schedule,
            #[ignore = "RED: worst outages 31.92, 63.20, 90.84, 195.42 h against 24 h"]
            story_19_2b_r3_g6_hop_1000x_and_10000x_resumes_within_24h,
            story_19_2b_r3_g6_makes_no_earlier_table_worse;
        Rule::StampGap(30) =>
            #[ignore = "RED: 132 of 690 runs break the attack test"]
            story_19_2b_r3_g30_on_purpose_gains_no_blocks_over_schedule,
            #[ignore = "RED: worst outages 62.37, 137.05, 199.95, 437.44 h against 24 h"]
            story_19_2b_r3_g30_hop_1000x_and_10000x_resumes_within_24h,
            story_19_2b_r3_g30_makes_no_earlier_table_worse;
    }

    // ------------------------------------------------------------ the red rows' figures, pinned

    #[test]
    fn story_19_2b_pinned_attack_figures() {
        // per rule: (strategy, runs, runs that break the attack test, worst blocks beyond threshold 1's bound)
        type Rows = &'static [(&'static str, usize, usize, f64)];
        let pinned: [(Rule, Rows); 5] = [
            (Rule::Cap(24), &[("hop", 192, 81, 10.4), ("hop_false", 192, 140, 14.4), ("hop_false mirror", 192, 84, 10.8), ("trigger (to a tenth)", 96, 38, -4.0), ("trigger (to a half)", 96, 65, 20.6), ("limit", 18, 0, -4.0)]),
            (Rule::Cap(60), &[("hop", 192, 81, 10.4), ("hop_false", 192, 140, 14.4), ("hop_false mirror", 192, 82, 10.8), ("trigger (to a tenth)", 96, 38, -4.0), ("trigger (to a half)", 96, 65, 20.6), ("limit", 18, 0, -4.0)]),
            (Rule::Eda, &[("hop", 192, 20, -4.0), ("hop_false", 192, 73, -4.0), ("hop_false mirror", 192, 9, -4.0), ("trigger", 96, 0, -4.0), ("limit", 18, 0, -4.0)]),
            (Rule::StampGap(6), &[("hop", 192, 34, 1.1), ("hop_false", 192, 152, 10.1), ("hop_false mirror", 192, 37, 3.3), ("trigger", 96, 2, -3.6), ("limit", 18, 0, -4.0)]),
            (Rule::StampGap(30), &[("hop", 192, 24, -4.0), ("hop_false", 192, 88, -4.0), ("hop_false mirror", 192, 20, -4.0), ("trigger", 96, 0, -4.0), ("limit", 18, 0, -4.0)]),
        ];
        for (rule, rows) in pinned {
            let got = summarize(&judge(rule, &attacks_for(rule)));
            assert_eq!(got.len(), rows.len(), "{}", rule.name());
            for (g, (strategy, runs, broken, excess)) in got.iter().zip(rows) {
                assert_eq!((g.strategy, g.runs, g.broken), (*strategy, *runs, *broken), "{}", rule.name());
                assert!((g.worst_over_excess - excess).abs() < 0.06, "{} {strategy}: worst excess {:.2}, pinned {excess}", rule.name(), g.worst_over_excess);
            }
        }
    }

    #[test]
    fn story_19_2b_pinned_help_figures() {
        // the longest outage in hours, worst over exact and five seeds, in HELP_CELLS order
        let pinned = [
            [135.10, 427.22, 1192.64, 4304.03],
            [69.67, 181.07, 488.08, 1782.01],
            [63.96, 126.53, 367.92, 1150.78],
            [106.78, 198.49, 819.89, 1986.28],
            [31.92, 63.20, 90.84, 195.42],
            [62.37, 137.05, 199.95, 437.44],
        ];
        for (rule, row) in RULES.into_iter().zip(pinned) {
            for ((drop, phase), want) in HELP_CELLS.into_iter().zip(row) {
                let worst = help_cell(rule, drop, phase).iter().map(|h| h.longest_outage_secs()).fold(0.0, f64::max) / 3600.0;
                assert!((worst - want).abs() <= 0.006, "{} {drop}x {phase}: {worst:.3} h, pinned {want}", rule.name());
            }
        }
    }

    #[test]
    fn story_19_2b_pinned_s2_figures_under_the_raised_caps() {
        for (ratio, want) in [(24, 48.72), (60, 36.66)] {
            for stall in STALLS_SECS {
                let r = stall_recovery_with(with_rule(Rule::Cap(ratio)), stall);
                assert!((r.mean_block_secs - want).abs() <= 0.006, "cap {ratio}, stall {stall}: {:.3} s", r.mean_block_secs);
                assert_eq!(r.refused_stamps, 0);
            }
        }
    }

    /// Not a threshold: the finding of the `hop_false` rows, as the extra row measures it (a 100x pool, 90 blocks of median + 1).
    #[test]
    fn story_19_2b_pinned_median_stamp_departure() {
        let r = median_stamp_departure(Rule::R0, 100, 90, 1);
        assert!((r.pool_hours - 92.62).abs() < 0.01, "{r:?}");
        assert!((r.difficulty_over_equilibrium - 3704.88).abs() < 0.1, "{r:?}");
        assert!((r.first_block_hours - 6174.80).abs() < 0.1, "{r:?}");
    }

    /// The caps' "worse than today" test is ignored for S2, so this holds that S2 is ALL it reports; and D-833 re-derived on five seeds.
    #[test]
    fn story_19_2b_pinned_the_raised_caps_break_only_s2() {
        for ratio in [24, 60] {
            let got = measure_earlier(Rule::Cap(ratio));
            let worse = worse_than_today(&got, today());
            assert!(worse.len() == 3 && worse.iter().all(|w| w.starts_with("S2 ")), "cap {ratio}: {worse:?}");
            assert!(got.l2_ten_seeds.iter().all(|m| (60.40..=60.44).contains(m)), "cap {ratio}: {:?}", got.l2_ten_seeds);
        }
    }

    /// DW-1305: the fastest and slowest mean block over S6, S7 and S8, every share and seed.
    #[test]
    fn story_19_2b_pinned_dw1305_figures() {
        let pinned = [(60.61, 64.22), (60.37, 60.44), (60.37, 60.44), (60.61, 64.22), (56.49, 63.56), (60.61, 64.22)];
        for (rule, (lo, hi)) in RULES.into_iter().zip(pinned) {
            let e = measure_earlier(rule);
            let means: Vec<f64> = e
                .s6
                .iter()
                .flatten()
                .map(|r| r.mean_block_secs)
                .chain(e.s7.iter().flatten().copied())
                .chain(e.s8.iter().flatten().map(|r| r.mean_block_secs))
                .collect();
            let (min, max) = means.iter().fold((f64::INFINITY, 0.0f64), |(a, b), m| (a.min(*m), b.max(*m)));
            assert!((min - lo).abs() <= 0.006 && (max - hi).abs() <= 0.006, "{}: {min:.3} to {max:.3}", rule.name());
        }
    }

    /// Question 1's first block in hours, (exact, worst of all six), in HELP_CELLS order.
    #[test]
    fn story_19_2b_pinned_first_block_figures() {
        let pinned = [
            [(10.20, 39.33), (15.35, 59.12), (101.85, 419.08), (153.78, 607.18)],
            [(10.47, 48.63), (15.35, 58.83), (99.11, 276.87), (153.38, 614.29)],
            [(10.47, 49.08), (15.35, 58.85), (99.11, 305.74), (153.20, 607.06)],
            [(10.26, 38.76), (15.35, 58.98), (106.78, 448.63), (154.06, 612.94)],
            [(1.44, 2.89), (1.75, 3.43), (5.42, 14.44), (5.53, 11.07)],
            [(3.16, 6.30), (3.89, 7.66), (10.71, 23.83), (12.39, 24.74)],
        ];
        for (rule, row) in RULES.into_iter().zip(pinned) {
            for ((drop, phase), (exact, worst)) in HELP_CELLS.into_iter().zip(row) {
                let v = help_cell(rule, drop, phase);
                let max = v.iter().map(|h| h.worst_first_block_secs).fold(0.0, f64::max) / 3600.0;
                let got = v[0].worst_first_block_secs / 3600.0;
                assert!((got - exact).abs() <= 0.006 && (max - worst).abs() <= 0.006, "{} {drop}x {phase}: {got:.3}, {max:.3}", rule.name());
            }
        }
    }

    /// The T4 extra rows the record quotes: (strategy, runs, broken, worst blocks beyond threshold 1's bound). They move no threshold.
    #[test]
    fn story_19_2b_pinned_extra_figures() {
        type Rows = &'static [(&'static str, usize, usize, f64)];
        const CHEAP: &str = "extra: mines only while cheap";
        const PARENT: &str = "extra: limit stamp only on a true-stamped parent";
        const PAIR: &str = "extra: median + 1 then the limit, alternately";
        const FORGE: &str = "extra: forges a lagging median";
        let pinned: [(Rule, Rows); 5] = [
            (Rule::Cap(24), &[("extra: trigger on the capped difficulty (tenth)", 96, 27, -4.0), ("extra: trigger on the capped difficulty (half)", 96, 53, 31.4), (PARENT, 12, 0, -4.0), (PAIR, 12, 5, -3.5), (FORGE, 12, 3, -3.7), (CHEAP, 24, 20, 21.3)]),
            (Rule::Cap(60), &[("extra: trigger on the capped difficulty (tenth)", 96, 28, -4.0), ("extra: trigger on the capped difficulty (half)", 96, 62, 51.0), (PARENT, 12, 0, -4.0), (PAIR, 12, 5, -3.5), (FORGE, 12, 3, -3.7), (CHEAP, 24, 20, 21.3)]),
            (Rule::Eda, &[("extra: mines while the condition holds", 96, 36, -4.0), (PARENT, 12, 0, -4.0), (PAIR, 12, 0, -4.3), (FORGE, 12, 0, -4.0), (CHEAP, 24, 0, -4.0)]),
            (Rule::StampGap(6), &[("extra: waits for 2 G", 96, 46, -3.6), ("extra: waits for 10 G", 96, 21, 1.0), ("extra: joins at G with limit stamps", 96, 8, -2.3), (PARENT, 12, 0, -4.0), (PAIR, 12, 12, 55.0), (FORGE, 12, 11, 95.2), (CHEAP, 24, 1, -4.0)]),
            (Rule::StampGap(30), &[("extra: waits for 2 G", 96, 22, -4.0), ("extra: waits for 10 G", 96, 12, -4.0), ("extra: joins at G with limit stamps", 96, 0, -4.0), (PARENT, 12, 0, -4.0), (PAIR, 12, 0, -4.3), (FORGE, 12, 0, -4.0), (CHEAP, 24, 0, -4.0)]),
        ];
        for (rule, rows) in pinned {
            let got = summarize(&judge(rule, &extra_attacks_for(rule)));
            assert_eq!(got.len(), rows.len(), "{}", rule.name());
            for (g, (strategy, runs, broken, excess)) in got.iter().zip(rows) {
                assert_eq!((g.strategy, g.runs, g.broken, g.refused_stamps), (*strategy, *runs, *broken, 0), "{}", rule.name());
                assert!((g.worst_over_excess - excess).abs() < 0.06, "{} {strategy}: worst excess {:.2}, pinned {excess}", rule.name(), g.worst_over_excess);
            }
        }
    }

    /// The median-stamp finding depends on who wins each block: the next block in hours on each seed of `SEEDS`.
    #[test]
    fn story_19_2b_pinned_median_stamp_departure_by_seed() {
        for (drop, phase, want) in [(10, 90, [0.16, 0.36, 0.45, 0.31, 0.25]), (100, 60, [0.48; 5]), (100, 90, [6174.80, 6174.80, 301.52, 5.88, 6174.80])] {
            for (seed, hours) in SEEDS.into_iter().zip(want) {
                let r = median_stamp_departure(Rule::R0, drop, phase, seed);
                assert!((r.first_block_hours - hours).abs() <= 0.006, "{drop}x {phase} seed {seed}: {r:?}");
            }
        }
    }

    // ------------------------------------------------------------ the lab's arithmetic the pins rest on

    /// `r2_eda` at its edges: `> 72 T` and not `>=`; `parent - 6`; `min(W, P * 4 / 5)`; the floor.
    #[test]
    fn story_19_2b_the_emergency_cut_boundary() {
        let c = with_rule(Rule::Eda);
        let put = |ch: &mut Chain, stamp: u64, d: u64| {
            ch.clock = stamp as f64;
            assert_eq!(ch.publish(d, stamp), stamp);
        };
        // 30 blocks `spacing` apart; `nudge` moves the stamp that many places back from the tip by the given seconds
        let build = |spacing: u64, nudge: Option<(usize, i64)>, last_d: u64| {
            let mut ch = Chain::new(c, GENESIS_STAMP, GENESIS_STAMP as f64, 1);
            ch.settle(LAUNCH_HASHRATE, c.window + 1);
            let t0 = ch.last_stamp();
            for i in 1..=30u64 {
                let moved = match nudge {
                    Some((back, by)) if 30 - back as u64 == i => by,
                    _ => 0,
                };
                let d = if i == 30 { last_d } else { 60_000_000 };
                put(&mut ch, (t0 + i * spacing).checked_add_signed(moved).expect("stamp"), d);
            }
            ch
        };
        let big = 1_000_000_000;
        assert!(!build(720, None, big).eda_condition(), "exactly 72 T is not over it");
        assert!(build(720, Some((5, 1)), big).eda_condition(), "median(parent) one second later");
        assert!(build(720, Some((11, -1)), big).eda_condition(), "median(parent - 6) one second earlier");
        // W is the smaller: no further cut
        let ch = build(721, None, big);
        assert!(ch.eda_condition() && ch.node_difficulty() < big / 5 * 4);
        assert_eq!(ch.next_difficulty(), ch.node_difficulty());
        // four fifths of the parent is the smaller
        let ch = build(721, None, 1_000_000);
        assert!(ch.eda_condition() && ch.node_difficulty() > 800_000);
        assert_eq!(ch.next_difficulty(), 800_000);
        // and never under the floor
        let ch = build(721, None, c.min_difficulty);
        assert_eq!(ch.next_difficulty(), c.min_difficulty);
    }

    /// Two miners with different stamps, one of them gated: the integral, the winner share and the seconds mined, against an independent
    /// millisecond integration.
    #[test]
    fn story_19_2b_the_two_miner_solve_matches_the_integral() {
        let c = with_rule(Rule::StampGap(6));
        let big_g = 6 * c.target_time;
        let ftl = c.future_time_limit;
        for gate in [None, Some(big_g)] {
            let mut ch = Chain::new(c, GENESIS_STAMP, GENESIS_STAMP as f64, 1);
            ch.settle(LAUNCH_HASHRATE, c.window + 1);
            ch.clock += 0.25;
            let h = LAUNCH_HASHRATE / 50.0;
            let (start, parent, w) = (ch.clock, ch.last_stamp(), ch.next_difficulty());
            let miners = [Miner { frac: 0.3, want: Want::Limit, joins_after_gap: gate }, Miner { frac: 0.7, want: Want::True, joins_after_gap: None }];
            let f = ch.find(h, miners, Solve::Exact);
            let rate = |i: usize, second: u64| {
                let stamp = second + if i == 0 { ftl } else { 0 };
                let g = stamp - parent;
                if i == 0 && gate.is_some_and(|x| g <= x) {
                    return 0.0;
                }
                h * miners[i].frac / stamp_discount(w, big_g, g, c.min_difficulty) as f64
            };
            let (mut sum, mut active, mut x) = (0.0, [0.0f64; 2], 0.0);
            while x < f.dt {
                let len = f64::min(0.001, f.dt - x);
                let second = (start + x + len / 2.0).floor() as u64;
                for (i, a) in active.iter_mut().enumerate() {
                    let r = rate(i, second);
                    sum += r * len;
                    *a += if r > 0.0 { len } else { 0.0 };
                }
                x += len;
            }
            assert!((sum - 1.0).abs() < 1e-3, "gate {gate:?}: integral {sum}");
            let end = ch.clock.floor() as u64;
            let (a, b) = (rate(0, end), rate(1, end));
            assert!((f.share[0] - a / (a + b)).abs() < 1e-9 && (f.share[1] - b / (a + b)).abs() < 1e-9, "gate {gate:?}: share {:?}", f.share);
            for i in 0..2 {
                assert!((f.active_secs[i] - active[i]).abs() < 0.01, "gate {gate:?}: miner {i} mined {} against {}", f.active_secs[i], active[i]);
            }
            if gate.is_some() {
                assert!(f.active_secs[0] < f.active_secs[1], "the gated miner joined late");
            }
        }
    }
}
