//! Story 19.2d (D-908): checks of the laboratory's own arithmetic for the new rules, and the room's reproduced figure. Not pass lines.
//! `[SIMULATION]`

mod difficulty_lab {
    use agc_difficulty_lab::*;

    #[test]
    fn story_19_2d_asert_integer_form_is_within_2e_4_of_the_reference() {
        // aserti3-2d's cubic is published as within 0.013 % of 2^x; the 16-bit exponent and the two floors add under 0.002 %
        let worst = asert_worst_error();
        assert!(worst > 0.0 && worst < 2e-4, "worst relative difference {worst:e}");
        let (min, max) = (600_000, u64::MAX);
        assert_eq!(asert_difficulty(6_000_000, 0, 3_600, min, max), 6_000_000);
        assert_eq!(asert_difficulty(6_000_000, 3_600, 3_600, min, max), 12_000_000);
        assert_eq!(asert_difficulty(6_000_000, -3_600, 3_600, min, max), 3_000_000);
        // saturates at both ends, however far
        assert_eq!(asert_difficulty(6_000_000, -1_000_000_000_000, 3_600, min, max), min);
        assert_eq!(asert_difficulty(6_000_000, 1_000_000_000_000, 3_600, min, max), max);
        // monotone through every fraction step across one doubling
        let mut last = 0;
        for ahead in 0..=14_400 {
            let d = asert_difficulty(1 << 40, ahead, 14_400, min, max);
            assert!(d >= last, "ahead {ahead}");
            last = d;
        }
    }

    #[test]
    fn story_19_2d_asert_reads_the_parent_against_the_anchor() {
        let c = with_rule(Rule::Asert(3_600));
        let mut ch = Chain::new(c, GENESIS_STAMP, GENESIS_STAMP as f64, 1);
        ch.settle(LAUNCH_HASHRATE, c.window + 1);
        assert_eq!(ch.next_difficulty(), 6_000_000);
        // one block found at once, stamped with its parent's second: the chain is 60 s ahead of schedule
        ch.publish(6_000_000, ch.clock.floor() as u64);
        let ahead = i128::from(c.target_time) - i128::from(ch.last_stamp() - ch.stamps()[ch.stamps().len() - 2]);
        assert_eq!(ahead, 60);
        assert_eq!(ch.next_difficulty(), asert_difficulty(6_000_000, ahead, 3_600, c.min_difficulty, c.max_difficulty));
        // a chain from genesis is anchored there, at the floor
        let ch = Chain::new(c, GENESIS_STAMP, GENESIS_STAMP as f64, 1);
        assert_eq!(ch.next_difficulty(), c.min_difficulty);
    }

    #[test]
    fn story_19_2d_the_rise_cap_the_median_anchor_and_the_one_block_window() {
        let build = |rule: Rule| {
            let c = with_rule(rule);
            let mut ch = Chain::new(c, GENESIS_STAMP, GENESIS_STAMP as f64, 1);
            ch.settle(LAUNCH_HASHRATE, c.window + 1);
            // thirty blocks found at once: today's difficulty runs up
            for _ in 0..30 {
                ch.clock += 0.001;
                let d = ch.next_difficulty();
                ch.publish(d, ch.clock.floor() as u64);
            }
            ch
        };
        let ch = build(Rule::RiseCap(1_020));
        let parent = *ch.difficulties().last().unwrap();
        assert!(ch.node_difficulty() > parent * 102 / 100);
        assert_eq!(ch.next_difficulty(), parent * 1_020 / 1_000);
        // the cap of 2 binds after a cheap block: the window's average is then more than twice the parent
        let settled = |rule: Rule| {
            let c = with_rule(rule);
            let mut ch = Chain::new(c, GENESIS_STAMP, GENESIS_STAMP as f64, 1);
            ch.settle(LAUNCH_HASHRATE, c.window + 1);
            ch
        };
        let mut ch = settled(Rule::StampGapCap2(6));
        ch.clock += 60.0;
        ch.publish(600_000, ch.clock.floor() as u64);
        assert!(ch.node_difficulty() > 1_200_000);
        assert_eq!(ch.next_difficulty(), 1_200_000);

        // on a settled chain the median is five blocks behind the parent, so the two anchors give different discounts
        let ch = settled(Rule::MedianGap(12));
        let (w, median) = (ch.next_difficulty(), ch.median());
        assert_eq!(ch.gap_anchor(), median);
        assert!(median < ch.last_stamp());
        assert_eq!(ch.difficulty_for_stamp(median + 720), w);
        assert_eq!(ch.difficulty_for_stamp(median + 1_440), w / 2);
        assert!(ch.difficulty_for_stamp(ch.last_stamp() + 720) < w, "anchored on the parent this stamp would not be discounted");

        let mut ch = build(Rule::OneBlockGap(6));
        let w = ch.next_difficulty();
        ch.clock += 720.0;
        let stamp = ch.clock.floor() as u64;
        let work = ch.difficulty_for_stamp(stamp);
        assert!(work < w);
        ch.publish(work, stamp);
        assert_eq!(*ch.difficulties().last().unwrap(), w, "the window records W");
        assert_eq!(ch.blocks.last().unwrap().difficulty, work, "the block's work is the discounted figure");
    }

    #[test]
    fn story_19_2d_the_lower_clamp_counts_a_frozen_stamp_as_a_sixth_of_a_target() {
        let stamps: Vec<u64> = (0..91).map(|i| 1_000 + i).collect();
        let diffs = vec![6_000_000u64; 91];
        assert_eq!(lwma_copy_clamped(&stamps, &diffs, 60, 1, 360), Some(360_000_000));
        assert_eq!(lwma_copy_clamped(&stamps, &diffs, 60, 10, 360), Some(36_000_000));

        // through the chain: `e_clamp`'s next target is the clamped copy at T / 6 over frozen stamps, and not today's
        let c = with_rule(Rule::ClampedGap(30));
        let mut ch = Chain::new(c, GENESIS_STAMP, GENESIS_STAMP as f64, 1);
        ch.settle(LAUNCH_HASHRATE, c.window + 1);
        for _ in 0..40 {
            ch.clock += 60.0;
            let (d, stamp) = (ch.next_difficulty(), ch.median() + 1);
            ch.publish(d, stamp);
        }
        let from = ch.stamps().len() - (c.window + 1);
        let at = |floor| lwma_copy_clamped(&ch.stamps()[from..], &ch.difficulties()[from..], 60, floor, 360);
        assert_eq!(Some(ch.next_difficulty()), at(10));
        assert_eq!(Some(ch.node_difficulty()), at(1), "the copy at floor 1 is the node's own LWMA on irregular stamps");
        assert_ne!(at(10), at(1));
    }

    /// The long steps of a long stamp-reading solve against the closed form of the same integral: rate `h * g / (W * G)`.
    #[test]
    fn story_19_2d_a_long_discounted_solve_matches_its_integral() {
        // no difficulty floor, so the discount keeps falling for the whole solve; W large, so the integer division costs nothing
        let mut c = with_rule(Rule::MedianGap(12));
        c.min_difficulty = 1;
        let mut ch = Chain::new(c, GENESIS_STAMP, GENESIS_STAMP as f64, 1);
        ch.settle(LAUNCH_HASHRATE * 1_000.0, c.window + 1);
        let (w, start, anchor) = (ch.next_difficulty(), ch.clock, ch.gap_anchor());
        let h = 0.1;
        let f = ch.find(h, [Miner::all(Want::True), Miner::NONE], Solve::Exact);
        assert!(f.dt > 2e6, "{} s: the long steps were not reached", f.dt);
        let big_g = 720.0;
        let lag = start - anchor as f64;
        // 1 = (big_g - lag) h / w + h / (w big_g) * ((lag + t)^2 - big_g^2) / 2
        let rest = 1.0 - (big_g - lag) * h / w as f64;
        let want = (big_g * big_g + 2.0 * rest * w as f64 * big_g / h).sqrt() - lag;
        assert!((f.dt - want).abs() / want < 1e-4, "{} against {want}", f.dt);
    }

    #[test]
    fn story_19_2d_the_24_hour_surplus_matches_a_brute_force() {
        let mut rng = Rng(5);
        let mut t = 0.0;
        let times: Vec<f64> = (0..600)
            .map(|i| {
                t += rng.exp(if (i / 100) % 2 == 0 { 10.0 } else { 900.0 });
                t
            })
            .collect();
        let mut all = vec![0.0];
        all.extend(&times);
        let mut want = 0.0f64;
        for i in 0..all.len() {
            for j in i + 1..all.len() {
                if all[j] - all[i] <= 3_600.0 {
                    want = want.max((j - i) as f64 - (all[j] - all[i]) / 60.0);
                }
            }
        }
        assert!((peak_surplus(0.0, times.into_iter(), 60.0, 3_600.0) - want).abs() < 1e-9);
    }

    /// D-908: Jean's own re-implementation gives 6,175 h at 3,705 x for a 99 % pool at 90 blocks; his curve below it too.
    #[test]
    fn story_19_2d_reproduces_jeans_6175_hours() {
        let c = Constants::mainnet();
        let r = dw_run(c, 99.0, 90, true, Solve::Exact, 1);
        assert!((r.next_wait_secs / 3600.0 - 6174.80).abs() < 0.01, "{r:?}");
        assert!((r.over_equilibrium - 3704.88).abs() < 0.1, "{r:?}");
        for (stay, hours) in [(60, 0.48), (66, 1.21), (72, 4.27), (78, 24.85), (84, 291.98)] {
            let r = dw_run(c, 99.0, stay, true, Solve::Exact, 1);
            assert!((r.next_wait_secs / 3600.0 - hours).abs() < 0.006, "{stay}: {r:?}");
        }
    }

    // ------------------------------------------------------------ the red rows' figures, pinned

    /// In order: today's rule, then `ROUND2`.
    fn all_rules() -> impl Iterator<Item = Rule> {
        std::iter::once(Rule::R0).chain(ROUND2)
    }

    #[test]
    fn story_19_2d_pinned_dw1912_failures_and_the_closing_cap() {
        let got: Vec<usize> = all_rules().map(|r| dw_runs(r).iter().filter(|x| !x.passes()).count()).collect();
        assert_eq!(got, [81, 30, 0, 0, 52, 22, 1, 1, 0, 0, 0]);
        assert_eq!(largest_closing_cap(), Some(1_012));
        assert!((1_001..=1_012).all(|pm| dw_runs(Rule::RiseCap(pm)).iter().all(DwRun::passes)));
        // report only: today's withheld branch released early passes 24 h from 78 blocks, below D-908's cells
        for drop in pass_lines::DW_DROPS {
            assert_eq!(worst_early_release(Rule::R0, drop).2, Some(78), "{drop}");
        }
    }

    #[test]
    fn story_19_2d_pinned_trigger_failures() {
        let got: Vec<(usize, usize)> = all_rules().map(|r| judge_trigger(r)).map(|t| (t.broken, t.runs)).collect();
        let want = [(0, 408), (372, 408), (397, 408), (403, 408), (142, 408), (257, 408), (177, 792), (26, 792), (27, 792), (683, 792), (19, 792)];
        assert_eq!(got, want);
    }

    #[test]
    fn story_19_2d_pinned_fork_choice_displaced_blocks() {
        let want: [(Rule, [usize; 4]); 5] = [
            (Rule::MedianGap(12), [127, 41, 10_409, 4_972]),
            (Rule::MedianGap(20), [67, 28, 9_634, 3_679]),
            (Rule::StampGapCap2(6), [81, 238, 11_590, 8_351]),
            (Rule::ClampedGap(30), [1, 9, 1, 50]),
            (Rule::OneBlockGap(6), [39, 26, 6_014, 1_364]),
        ];
        for (rule, row) in want {
            assert_eq!(fc_displaced(rule).iter().map(|x| x.2).collect::<Vec<_>>(), row, "{}", rule.name());
        }
        assert!(fc_displaced(Rule::R0).iter().all(|x| x.2 == 0), "today one block outweighs none");
    }

    #[test]
    fn story_19_2d_pinned_dw1305_figures() {
        let want = [
            (60.61, 64.22),
            (60.00, 60.00),
            (60.00, 60.00),
            (59.99, 60.01),
            (60.61, 64.22),
            (60.59, 64.13),
            (60.48, 63.78),
            (60.61, 64.22),
            (56.29, 63.56),
            (55.44, 60.71),
            (60.59, 64.32),
        ];
        for (rule, (lo, hi)) in all_rules().zip(want) {
            let (min, max) = dw1305(&measure_earlier(rule));
            let max = max.into_iter().fold(0.0, f64::max);
            assert!((min - lo).abs() <= 0.006 && (max - hi).abs() <= 0.006, "{}: {min:.3} to {max:.3}", rule.name());
        }
    }

    /// Lines 2, 4 and 5 fail only in `#[ignore]`d rows: their counts are pinned here so a changed measurement shows in a normal run.
    #[test]
    fn story_19_2d_pinned_fake_lateness_back_dating_and_earlier_table_failures() {
        let got: Vec<(usize, usize, usize)> = all_rules()
            .map(|rule| {
                let fake = judge(rule, &pass_lines::fake_lateness_attacks())
                    .iter()
                    .filter(|r| pass_lines::whole_run_excess(r.got.over_schedule(), r.control.over_schedule()) > 1e-6)
                    .count();
                let mut worse = worse_than_today(&measure_earlier(rule), today());
                worse.extend(s1_worse(rule));
                (fake, backdating_broken(rule).len(), worse.len())
            })
            .collect();
        assert_eq!(got, [(0, 0, 0), (1, 9, 20), (0, 10, 21), (0, 10, 21), (0, 7, 13), (0, 8, 17), (9, 0, 3), (0, 0, 2), (31, 0, 5), (66, 7, 26), (1, 0, 38)]);
    }

    /// The second half of line 3 passes for every stamp-reading rule; 19.2b's two rules' first half is red too.
    #[test]
    fn story_19_2d_pinned_fork_choice_work_per_hash() {
        for rule in ROUND2.into_iter().filter(|r| r.gap_targets().is_some()).chain([Rule::StampGap(6), Rule::StampGap(30)]) {
            let over: Vec<FcWork> = fc_work(rule).into_iter().filter(|x| !pass_lines::fc_work_passes(x.got, x.r0)).collect();
            assert!(over.is_empty(), "{}: {over:?}", rule.name());
        }
        for (rule, worst) in [(Rule::StampGap(6), 8_385), (Rule::StampGap(30), 2_281)] {
            assert_eq!(fc_displaced(rule).iter().map(|x| x.2).max(), Some(worst), "{}", rule.name());
        }
    }

    /// REPORT ONLY (moves no line): what the room page says about the two cap values, past D-908's longest published stay of 600.
    #[test]
    fn story_19_2d_pinned_cap_figures_past_the_cells() {
        for (pm, first_failing, early_hours) in [(1_012, [680, 610, 610], 28.48), (1_010, [770, 740, 740], 23.79)] {
            let rule = Rule::RiseCap(pm);
            for (drop, want) in pass_lines::DW_DROPS.into_iter().zip(first_failing) {
                let fails = |stay: usize| {
                    [Solve::Exact, Solve::Random]
                        .into_iter()
                        .any(|s| (1..=5u64).any(|seed| !dw_run(with_rule(rule), f64::from(drop - 1), stay, false, s, seed).passes()))
                };
                assert_eq!((600..=1_440).step_by(10).find(|stay| fails(*stay)), Some(want), "{pm} {drop}");
            }
            let early = worst_early_release(rule, 100).0 / 3600.0;
            assert!((early - early_hours).abs() < 0.006, "{pm}: {early}");
        }
    }
}
