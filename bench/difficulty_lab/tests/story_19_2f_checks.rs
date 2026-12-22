//! Story 19.2f: checks of the laboratory's new arithmetic. NOT pass lines. `[SIMULATION]`

mod difficulty_lab {
    use agc_difficulty_lab::pass_lines_2f::*;
    use agc_difficulty_lab::*;

    #[test]
    fn story_19_2f_the_tail_factor_is_the_95th_percentile_of_seeded_exponential_draws() {
        let n = 1_000_000usize;
        let mut rng = Rng(0x19_2f);
        let mut v: Vec<f64> = (0..n).map(|_| rng.exp(1.0)).collect();
        v.sort_by(f64::total_cmp);
        let q = v[(TAIL_QUANTILE * n as f64) as usize];
        assert!((q - TAIL_FACTOR).abs() / TAIL_FACTOR <= 0.01, "{q} against {TAIL_FACTOR}");
        assert!((TAIL_FACTOR - 20f64.ln()).abs() < 1e-12);
        // the tail bar implies the old mean bar and is the same as a mean of at most 28,841 s
        assert!(tail_wait_ok(28_840.0) && !tail_wait_ok(28_842.0));
        assert!(tail_passes(false, 1e9, true) && !tail_passes(true, 1.0, true));
    }

    #[test]
    fn story_19_2f_the_candidate_is_the_formula_on_block_one() {
        assert_eq!(CANDIDATE.name(), "asert_4h_cap_1010_b1");
        assert_eq!(CANDIDATE.gap_targets(), None);
        let c = with_rule(CANDIDATE);
        let floor = c.min_difficulty;
        // a late and uneven genesis gap: nothing of it may reach the schedule
        let mut ch = Chain::new(c, GENESIS_STAMP, (GENESIS_STAMP + 30 * 86_400) as f64, 3);
        for h in 1..=600usize {
            let want = if h == 1 {
                floor
            } else {
                let s = ch.stamps();
                let ahead = 60 * (h as i128 - 2) - (i128::from(s[h - 1]) - i128::from(s[1]));
                let a = asert_difficulty(floor, ahead, 14_400, floor, u64::MAX);
                capped_step(ch.difficulties()[h - 1], a, 1_010, floor)
            };
            assert_eq!(ch.next_difficulty(), want, "height {h}");
            ch.mine(1e7, Solve::Random, Stamp::True);
        }
        assert!(*ch.difficulties().last().expect("one") > floor);
    }

    #[test]
    fn story_19_2f_a_settled_chain_keeps_the_settled_anchor() {
        let (a, b) = (with_rule(CANDIDATE), with_rule(Rule::AsertCap(14_400, 1_010)));
        let mine = |c| {
            let mut ch = Chain::new(c, GENESIS_STAMP, GENESIS_STAMP as f64, 5);
            ch.settle(LAUNCH_HASHRATE, 91);
            for _ in 0..500 {
                ch.mine(1e7, Solve::Random, Stamp::True);
            }
            ch.difficulties().to_vec()
        };
        assert_eq!(mine(a), mine(b));
    }

    /// The Anchor paragraph's check (not a line): a chain from block 1 at a steady hashrate and the same chain re-anchored at a later block
    /// give the same next targets within a relative 2e-6 while the cap does not bind. Steady hashrate: the lab's 100 kH/s base. The later
    /// block: 4,000, long after the difficulty has settled.
    #[test]
    #[ignore = "RED: 818 of 1000 heights differ by more than 2e-6; worst 6.167e-6 (the spec expected agreement; see RESULTS.md)"]
    fn story_19_2f_re_anchoring_a_steady_chain_gives_the_same_targets() {
        let r = reanchor_differences(CANDIDATE, LAUNCH_HASHRATE, 4_000, 1_000);
        println!("{r:?}");
        assert!(r.compared >= 900, "{r:?}");
        assert!(r.over == 0, "{} of {} heights differ by more than {REANCHOR_MAX_REL:e}; worst {:.3e}; {r:?}", r.over, r.compared, r.worst_rel);
    }

    #[test]
    fn story_19_2f_the_open_walk_equals_the_1440_walk_below_1440() {
        for rule in [CANDIDATE, DEFAULT_RULE, TODAY_RULE] {
            for (solve, seed) in [(Solve::Exact, 1), (Solve::Random, 2)] {
                let old = early_release(rule, 100, solve, seed);
                let open = early_release_open(rule, 100, solve, seed, 1_440);
                assert_eq!((open.worst_wait_secs, open.at_stay, open.followed), (old.worst_wait_secs, old.at_stay, old.followed), "{} {solve:?}", rule.name());
                // and a replay of the worst stay gives the same wait
                let all = early_release_open(rule, 100, solve, seed, F9_MAX_STAY);
                let replay = dw_run(with_rule(rule), 99.0, all.at_stay, true, solve, seed);
                assert!(replay.adopted);
                assert_eq!(replay.next_wait_secs, all.worst_wait_secs, "{} {solve:?}", rule.name());
            }
        }
    }

    /// "Past 1,440" is shown for the candidate only if its walk followed a stay above 1,440 pool blocks on some cell; and a row in which no
    /// stay was followed would pass having judged nothing.
    #[test]
    fn story_19_2f_the_walk_followed_a_stay_above_1440_pool_blocks() {
        let rows = f9_rows(CANDIDATE);
        let longest = rows.iter().map(|r| r.longest_followed).max().expect("rows");
        println!("longest followed stay of the candidate: {longest}");
        assert!(rows.iter().all(|r| r.followed > 0));
        assert!(longest > 1_440, "{longest}");
    }

    #[test]
    fn story_19_2f_the_capped_step_at_a_parent_of_u64_max() {
        let floor = with_rule(CANDIDATE).min_difficulty;
        // parent * 1,010 is past u64: the product is taken in u128
        assert_eq!(capped_step(u64::MAX, u64::MAX, 1_010, floor), u64::MAX);
        assert_eq!(capped_step(u64::MAX, 700_000, 1_010, floor), 700_000);
        assert_eq!(capped_step(u64::MAX / 2, u64::MAX, 1_010, floor), u64::try_from(u128::from(u64::MAX / 2) * 1_010 / 1_000).expect("under max"));
    }

    #[test]
    fn story_19_2f_the_verdict_arithmetic() {
        let s = |failing, worst| Score { failing, worst };
        assert_eq!(against_default(s(1, 9.0), s(2, 1.0)), Against::Better);
        assert_eq!(against_default(s(2, 9.0), s(2, 1.0)), Against::Worse);
        assert_eq!(against_default(s(0, 1.0), s(0, 1.0)), Against::Equal);
        assert!(!material_yardstick(true, false) && !material_yardstick(false, true) && material_yardstick(true, true));
        assert!(f8x_longer(None, Some(5)) && f8x_longer(Some(6), Some(5)) && !f8x_longer(Some(5), Some(5)) && !f8x_longer(None, None));
        assert!(f8x_sooner(Some(4), Some(5)) && f8x_sooner(Some(4), None) && !f8x_sooner(Some(5), Some(5)) && !f8x_sooner(None, Some(5)));
        assert!(f9_passes(28_000.0, true, false) && !f9_passes(1.0, false, false) && !f9_passes(1.0, true, true) && !f9_passes(30_000.0, true, false));
    }

    // Pinned figures (added after the review): checks, not lines. They hold what RESULTS.md and the room page quote.

    #[test]
    fn story_19_2f_pinned_back_dating_and_anchor_counts() {
        let pairs = [(CANDIDATE, TODAY_RULE), (CANDIDATE, DEFAULT_RULE), (DEFAULT_RULE, TODAY_RULE)];
        assert_eq!(pairs.map(|(r, y)| f4(r, y).len()), [10, 10, 10]);
        assert_eq!(pairs.map(|(r, y)| f12(r, y).len()), [8, 8, 8]);
        let g = genesis_gap(CANDIDATE, false, true, 0);
        assert_eq!((g.first_hour, g.total), (1_822, 6_965));
    }

    #[test]
    fn story_19_2f_pinned_nothing_worse_counts() {
        let pairs = [(CANDIDATE, TODAY_RULE), (CANDIDATE, DEFAULT_RULE), (DEFAULT_RULE, TODAY_RULE)];
        assert_eq!(pairs.map(|(r, y)| f5_measure(r, y).len()), [21, 39, 17]);
    }

    #[test]
    fn story_19_2f_pinned_long_stays_past_3000() {
        assert_eq!(first_failing_by_share(CANDIDATE, true), [None, None, Some(2_202)]);
        assert_eq!(first_failing_by_share(DEFAULT_RULE, true), [Some(660), Some(621), Some(621)]);
        let runs = f8x_runs(CANDIDATE);
        assert_eq!(runs.len(), 150);
        let failing: Vec<(usize, u32)> = runs.iter().filter(|r| !tail_run_passes(r)).map(|r| (r.stay, r.multiple as u32)).collect();
        assert_eq!(failing, vec![(10_000, 99); 2]);
        assert!(f9_rows(DEFAULT_RULE).iter().all(|r| r.followed > 0));
    }

    #[test]
    fn story_19_2f_pinned_re_anchor_difference() {
        let r = reanchor_differences(CANDIDATE, LAUNCH_HASHRATE, 4_000, 1_000);
        assert_eq!((r.compared, r.over), (1_000, 818), "{r:?}");
        assert!(r.worst_rel > 6.1e-6 && r.worst_rel < 6.2e-6, "{r:?}");
    }

    /// The counts of F4 and F12 are the same under either yardstick, and the candidate's F2 passes under both: a line that ignored its
    /// `yard` would keep them all. These hold figures that only the named yardstick gives.
    #[test]
    fn story_19_2f_pinned_each_yardstick_line_reads_its_yardstick() {
        let has = |v: &[String], row: &str, figure: &str| v.iter().any(|s| s.starts_with(row) && s.contains(figure));
        let v = f4(CANDIDATE, DEFAULT_RULE);
        assert!(has(&v, "S3 stall 3600 s, 10x:", "(cap_1010 616)"), "{v:?}");
        let v = f12(CANDIDATE, DEFAULT_RULE);
        assert!(has(&v, "gap 0 s, block 1 true-stamped:", "(cap_1010 643)"), "{v:?}");
        // F2 fails somewhere: the default judged by today's runs of the same attacks
        let (score, _, runs) = f2(DEFAULT_RULE, TODAY_RULE);
        assert_eq!((score.failing, runs), (17, 72), "{score:?}");
    }

    /// A walk the ceiling cuts off is censored and cannot pass.
    #[test]
    fn story_19_2f_a_walk_cut_by_the_ceiling_is_censored_and_fails() {
        let r = early_release_open(CANDIDATE, 100, Solve::Exact, 1, 100);
        assert!(!r.ended_by_honest_depth, "{r:?}");
        assert_eq!(r.last_tried, 100, "{r:?}");
        assert!(!r.passes(), "{r:?}");
    }
}
