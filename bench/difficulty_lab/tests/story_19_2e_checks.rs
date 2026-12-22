//! Story 19.2e: checks of the laboratory's new arithmetic and pins of the figures the room's page rests on. NOT pass lines (written after the
//! first run; they judge no rule). `[SIMULATION]`

mod difficulty_lab {
    use agc_difficulty_lab::pass_lines_2e::*;
    use agc_difficulty_lab::*;

    fn near(got: f64, want: f64, what: &str) {
        assert!((got - want).abs() <= 0.006 * want.abs().max(1.0), "{what}: {got} (pinned {want})");
    }

    #[test]
    fn story_19_2e_the_capped_step_floors_at_one_step_and_never_overflows() {
        // without the one-step floor a parent under 100 could never rise at 1.010 (under 84 at 1.012)
        assert_eq!(99 * 1_010 / 1_000, 99);
        assert_eq!(capped_step(99, 1_000, 1_010, 1), 100);
        assert_eq!(capped_step(83, 1_000, 1_012, 1), 84);
        assert_eq!(capped_step(1, 1_000, 1_010, 1), 2);
        // the LWMA below the bound passes through, a fall included; the floor holds
        assert_eq!(capped_step(1_000_000, 700_000, 1_010, 600_000), 700_000);
        assert_eq!(capped_step(1_000_000, 100, 1_010, 600_000), 600_000);
        assert_eq!(capped_step(1_000_000, 5_000_000, 1_010, 600_000), 1_010_000);
        assert_eq!(capped_step(u64::MAX, u64::MAX, 1_012, 600_000), u64::MAX);
        // a MainNet chain from genesis: the genesis records 1, the floor still applies
        assert_eq!(capped_step(1, 600_000, 1_010, 600_000), 600_000);
    }

    #[test]
    fn story_19_2e_the_second_bound_reads_1440_blocks_back() {
        let c = with_rule(Rule::CapLag(1_010, 2));
        // a chain from genesis: the floor stands for everything before block 1
        let mut ch = Chain::new(c, GENESIS_STAMP, GENESIS_STAMP as f64, 1);
        for _ in 0..1_439 {
            ch.mine(1e9, Solve::Exact, Stamp::True);
        }
        assert_eq!(ch.difficulties().len(), 1_440);
        assert_eq!(ch.next_difficulty(), 1_200_000);
        // block 1,441 reads the target 1,440 before it: block 1's, the floor
        ch.mine(1e9, Solve::Exact, Stamp::True);
        assert_eq!(ch.next_difficulty(), ch.difficulties()[1] * 2);
        // a settled chain: its synthetic history stands at the settled target
        let mut ch = Chain::new(c, GENESIS_STAMP, GENESIS_STAMP as f64, 1);
        ch.settle(LAUNCH_HASHRATE, c.window + 1);
        for _ in 0..200 {
            ch.mine(1e9, Solve::Exact, Stamp::True);
        }
        assert_eq!(ch.next_difficulty(), 12_000_000);
        for (rule, name) in [(Rule::RiseCap(1_010), "cap_1010"), (Rule::RiseCap(1_012), "cap_1012"), (Rule::AsertCap(3_600, 1_010), "asert_1h_cap_1010"), (Rule::CapLag(1_010, 64), "caplag_1010_k64")] {
            assert_eq!(rule.name(), name);
        }
    }

    #[test]
    fn story_19_2e_the_early_release_walk_equals_the_replayed_run() {
        for rule in [Rule::R0, Rule::RiseCap(1_010)] {
            for (solve, seed) in [(Solve::Exact, 1), (Solve::Random, 2)] {
                let walk = early_release(rule, 100, solve, seed);
                let replay = dw_run(with_rule(rule), 99.0, walk.at_stay, true, solve, seed);
                assert!(replay.adopted);
                assert_eq!(replay.next_wait_secs, walk.worst_wait_secs, "{} {solve:?}", rule.name());
                let first = walk.first_over_24h;
                if let Some(stay) = first {
                    let replay = dw_run(with_rule(rule), 99.0, stay, true, solve, seed);
                    assert!(replay.adopted && replay.next_wait_secs > 86_400.0);
                    assert!(dw_run(with_rule(rule), 99.0, stay - 1, true, solve, seed).next_wait_secs <= 86_400.0);
                }
            }
        }
    }

    #[test]
    fn story_19_2e_the_back_dated_gap_run_equals_dr2() {
        for gap in [0u64, 3_600, 86_400] {
            let (a, b) = (genesis_gap(Rule::R0, false, false, gap), dr2(gap, MINER_10MHS));
            assert_eq!((a.first_hour, a.total), (b.blocks_first_hour, b.blocks_total), "gap {gap}");
        }
    }

    #[test]
    fn story_19_2e_the_early_issuance_line_can_fail() {
        let cell = repeated_hop(Rule::CapLag(1_010, 2), 10_000, 180, 40);
        assert!(!l7_passes(cell.peak_lead), "{}", cell.describe());
        assert!(l7_passes(1_440.0) && !l7_passes(1_440.5));
        near(repeated_hop(Rule::CapLag(1_010, 2), 10_000, 180, 20).peak_lead, 1_426.0, "k2, 20 cycles");
        near(repeated_hop(Rule::RiseCap(1_010), 10_000, 180, 20).peak_lead, 1_000.0, "cap_1010, 20 cycles");
    }

    #[test]
    fn story_19_2e_pinned_early_release() {
        near(early_release(Rule::RiseCap(1_010), 100, Solve::Exact, 1).worst_wait_secs / 3600.0, 23.79, "1.010 exact");
        let random = early_release(Rule::RiseCap(1_010), 100, Solve::Random, 2);
        near(random.worst_wait_secs / 3600.0, 25.26, "1.010 random seed 2");
        assert_eq!((random.at_stay, random.first_over_24h.is_some()), (736, true));
        near(early_release(Rule::RiseCap(1_012), 100, Solve::Exact, 1).worst_wait_secs / 3600.0, 28.48, "1.012 exact");
    }

    #[test]
    fn story_19_2e_pinned_first_failing_stays() {
        let of = |rule| [10, 20, 100].map(|drop| first_failing_stay(rule, drop));
        assert_eq!(of(Rule::RiseCap(1_010)), [Some(770), Some(740), Some(740)]);
        assert_eq!(of(Rule::RiseCap(1_012)), [Some(680), Some(610), Some(610)]);
        assert_eq!(of(Rule::Asert(3_600)), [Some(630); 3]);
        assert_eq!(of(Rule::Asert(14_400)), [Some(2_530); 3]);
        assert_eq!(of(Rule::AsertCap(3_600, 1_010)), [None, None, Some(780)]);
        assert_eq!(of(Rule::CapLag(1_010, 64)), [Some(1_830), Some(1_760), Some(1_760)]);
    }

    /// D-855 says the chain saturates at `u64::MAX` "after about 2,600 blocks at any cap". It depends on the cap.
    #[test]
    fn story_19_2e_pinned_saturation_depends_on_the_cap() {
        let blocks = |permille| saturation_stay(Rule::RiseCap(permille), 100, 40_000).expect("saturates").0;
        assert_eq!([blocks(1_012), blocks(1_010), blocks(1_005), blocks(1_001)], [2_411, 2_890, 5_766, 28_769]);
        for rule in [Rule::AsertCap(3_600, 1_010), Rule::CapLag(1_010, 2)] {
            assert_eq!(saturation_stay(rule, 100, 40_000), None, "{}", rule.name());
        }
    }

    #[test]
    fn story_19_2e_pinned_join_costs() {
        let ramp_1000 = |rule| {
            let r = ramp_with(with_rule(rule), 1_000);
            (r.blocks_to_catch_up, r.extra_blocks.round() as u64)
        };
        assert_eq!(ramp_1000(Rule::R0), (24, 89));
        assert_eq!(ramp_1000(Rule::RiseCap(1_010)), (538, 564));
        assert_eq!(ramp_1000(Rule::RiseCap(1_012)), (435, 469));
        assert_eq!(ramp_1000(Rule::CapLag(1_010, 2)), (11_501, 10_828));
        let d = dr2_with(with_rule(Rule::RiseCap(1_010)), 0, MINER_10MHS);
        assert_eq!((d.blocks_first_hour, d.blocks_total), (647, 997));
    }

    /// L12's block-1 anchor: no running line test holds it (all four L12 rows are red and ignored).
    #[test]
    fn story_19_2e_pinned_genesis_anchor_against_block_one_anchor() {
        let of = |at_first| {
            let c = genesis_gap(Rule::Asert(3_600), at_first, true, 30 * 86_400);
            (c.first_hour, c.total)
        };
        assert_eq!(of(false), (43_712, 44_725));
        assert_eq!(of(true), (603, 1_483));
    }

    /// An early-release row in which no stay was followed would pass having judged nothing.
    #[test]
    fn story_19_2e_every_passing_early_release_row_judged_something() {
        for rule in [Rule::AsertCap(14_400, 1_010), Rule::CapLag(1_010, 2), Rule::CapLag(1_010, 4), Rule::CapLag(1_010, 16)] {
            let rows = l9_rows(rule);
            assert!(rows.len() == 120 && rows.iter().all(|r| r.followed > 0), "{}", rule.name());
        }
    }

    /// The restated line 6 is failed by TODAY's rule too: the attacker and the honest hopper do not join and leave at the same times.
    #[test]
    fn story_19_2e_pinned_line_6b_under_todays_rule() {
        let rows = l6b_rows(Rule::R0);
        assert_eq!((rows.len(), rows.iter().filter(|r| l6b_broken(r.excess())).count()), (408, 129));
        // the honest hopper against itself always passes
        assert!(rows.iter().filter(|r| r.strategy == "hop").all(|r| !l6b_broken(r.excess())));
    }
}
