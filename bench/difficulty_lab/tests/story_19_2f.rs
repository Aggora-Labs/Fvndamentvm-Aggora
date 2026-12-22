//! Story 19.2f (D-856, DW-1926): ASERT 4 h plus the 1.010 cap, anchored at block 1, against the lines of `src/pass_lines_2f.rs`.
//! `[CANDIDATE]` `[SIMULATION]`. Run: `cargo +1.95.0 test --release --no-default-features story_19_2f_`. F10 and F13 are in
//! `story_19_2f_two_views.rs`. A rule that misses a line is a RESULT: its row is `#[ignore]`d with its figure. No line is changed after a run.
//! The `#[ignore]` attributes (and this sentence) were added AFTER the run, from its output; nothing else in this file changed.
//!
//! Rows: `candidate`; `default` is the 1.010 cap alone (D-856 (b)); `today` is today's rule. For the yardstick lines (F2, F4, F5, F12) the
//! candidate is judged twice: `against_today` (the line as it stands) and `against_the_default`.

mod difficulty_lab {
    use agc_difficulty_lab::pass_lines_2e::{l14_passes, l7_passes, L14_MAX_MEAN_SECS, L7_MAX_LEAD_BLOCKS};
    use agc_difficulty_lab::pass_lines_2f::*;
    use agc_difficulty_lab::*;

    macro_rules! rows {
        ($line:ident: $($(#[$a:meta])* $name:ident => $rule:expr;)*) => {
            $(
            #[test]
            $(#[$a])*
            fn $name() {
                $line($rule);
            }
            )*
        };
    }

    // ------------------------------------------------------------ F11 / T1: the form, bit for bit

    /// THE GATE (T1): the lab's `asert_difficulty` against the implementation written by an author who had not seen it.
    #[test]
    fn story_19_2f_the_form_equals_an_independent_implementation() {
        let rows = |text: &'static str| text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
        let inputs: Vec<&str> = rows(include_str!("fixtures/asert_diff_grid.txt")).collect();
        let outputs: Vec<u64> = rows(include_str!("fixtures/asert_diff_independent.txt")).map(|l| l.parse().expect("a u64")).collect();
        assert_eq!(inputs.len(), outputs.len());
        assert!(inputs.len() >= F11_MIN_GRID, "{}", inputs.len());
        let (mut at_4h, mut differ, mut first) = (0usize, 0usize, None);
        let mut anchors = std::collections::BTreeSet::new();
        let (mut at_floor, mut at_max, mut around_zero) = (0usize, 0usize, std::collections::BTreeSet::new());
        let (mut lowest, mut highest) = (0i128, 0i128);
        for (line, want) in inputs.iter().zip(&outputs) {
            let f: Vec<&str> = line.split_whitespace().collect();
            let (d0, ahead, tau): (u64, i128, u64) = (f[0].parse().expect("d0"), f[1].parse().expect("ahead"), f[2].parse().expect("tau"));
            let (min, max): (u64, u64) = (f[3].parse().expect("min"), f[4].parse().expect("max"));
            let got = asert_difficulty(d0, ahead, tau, min, max);
            if got != *want {
                differ += 1;
                first.get_or_insert_with(|| format!("{line}: lab {got}, independent {want}"));
            }
            anchors.insert(d0);
            at_4h += usize::from(tau == 14_400);
            assert!(tau == 14_400 || tau == 3_600);
            at_floor += usize::from(*want == min);
            at_max += usize::from(*want == max);
            if tau == 14_400 && ahead.abs() <= 5 {
                around_zero.insert(ahead);
            }
            lowest = lowest.min(ahead / i128::from(tau));
            highest = highest.max(ahead / i128::from(tau));
        }
        // the grid is the one the spec asks for
        for a in [600_000, 6_000_000, 6_000_000_000, 6_000_000_000_000, 6_000_000_000_000_000, u64::MAX / 2] {
            assert!(anchors.contains(&a), "anchor {a}");
        }
        assert!(at_4h >= F11_MIN_AT_TAU_4H, "{at_4h}");
        assert_eq!(around_zero.len(), 11, "1 s steps around zero");
        assert!(lowest <= -12 && highest >= 24 && at_floor > 0 && at_max > 0, "{lowest} {highest} {at_floor} {at_max}");
        assert_eq!(differ, 0, "{differ} of {} grid inputs differ; first: {first:?}", inputs.len());
        println!("{} grid inputs ({at_4h} at tau 14,400): no difference", inputs.len());
        println!("tau 14,400, judging nothing: from f64 {:.3e}; from the vector-verified target form {:.3e}", form_distance_from_f64(14_400), form_distance_from_target_form(14_400));
    }

    // ------------------------------------------------------------ F1: DW-1912's cells, on the tail

    fn f1_line(rule: Rule) {
        let runs = dw_runs(rule);
        assert_eq!(runs.len(), 210);
        println!("{}: {}", rule.name(), tail_describe(&runs));
        let broken: Vec<&DwRun> = runs.iter().filter(|r| !tail_run_passes(r)).collect();
        assert!(broken.is_empty(), "{}: {}; worst: {}", rule.name(), tail_describe(&runs), dw_worst(&broken));
    }

    rows! { f1_line:
        story_19_2f_f1_dw1912_tail_candidate => CANDIDATE;
        story_19_2f_f1_dw1912_tail_default => DEFAULT_RULE;
        #[ignore = "RED: 84 of 210 fail the tail bar (control)"]
        story_19_2f_f1_dw1912_tail_today => TODAY_RULE;
    }

    // ------------------------------------------------------------ F2: fake lateness

    fn f2_line((rule, yard): (Rule, Rule)) {
        let (score, first, runs) = f2(rule, yard);
        assert_eq!(runs, 72);
        println!("{} against {}: {} of {runs} fail, worst {:+.1} blocks beyond; first: {first:?}", rule.name(), yard.name(), score.failing, score.worst);
        assert!(score.failing == 0, "{} against {}: {} of {runs} fake-lateness runs fail, worst {:+.1} blocks beyond; first: {first:?}", rule.name(), yard.name(), score.failing, score.worst);
    }

    rows! { f2_line:
        story_19_2f_f2_candidate_against_today => (CANDIDATE, TODAY_RULE);
        story_19_2f_f2_candidate_against_the_default => (CANDIDATE, DEFAULT_RULE);
        #[ignore = "RED: 17 of 72 fake-lateness runs fail, worst +25.3 blocks beyond (control)"]
        story_19_2f_f2_default_against_today => (DEFAULT_RULE, TODAY_RULE);
    }

    // ------------------------------------------------------------ F4: back-dating

    fn f4_line((rule, yard): (Rule, Rule)) {
        let broken = f4(rule, yard);
        for b in &broken {
            println!("{}: {b}", rule.name());
        }
        assert!(broken.is_empty(), "{} against {}: {} back-dating cells worse; first: {}", rule.name(), yard.name(), broken.len(), broken[0]);
    }

    rows! { f4_line:
        #[ignore = "RED: 10 back-dating cells worse; S3 1 h stall 10x takes 4934 blocks (r0 562)"]
        story_19_2f_f4_candidate_against_today => (CANDIDATE, TODAY_RULE);
        #[ignore = "RED: 10 back-dating cells worse; S3 1 h stall 10x takes 4934 blocks (cap_1010 616)"]
        story_19_2f_f4_candidate_against_the_default => (CANDIDATE, DEFAULT_RULE);
        #[ignore = "RED: 10 back-dating cells worse; S3 1 h stall 10x takes 616 blocks (r0 562) (control)"]
        story_19_2f_f4_default_against_today => (DEFAULT_RULE, TODAY_RULE);
    }

    // ------------------------------------------------------------ F5: no earlier table worse

    fn f5_line((rule, yard): (Rule, Rule)) {
        let worse = f5_measure(rule, yard);
        for w in &worse {
            println!("{}: {w}", rule.name());
        }
        assert!(worse.is_empty(), "{} against {}: {} lines worse; first: {}", rule.name(), yard.name(), worse.len(), worse[0]);
    }

    rows! { f5_line:
        #[ignore = "RED: 21 lines worse; L1 gap 0 s: 1821 blocks in the first hour (r0 100)"]
        story_19_2f_f5_candidate_against_today => (CANDIDATE, TODAY_RULE);
        #[ignore = "RED: 39 lines worse; L1 gap 0 s: 1821 blocks in the first hour (cap_1010 647)"]
        story_19_2f_f5_candidate_against_the_default => (CANDIDATE, DEFAULT_RULE);
        #[ignore = "RED: 17 lines worse; L1 gap 0 s: 647 blocks in the first hour (r0 100) (control)"]
        story_19_2f_f5_default_against_today => (DEFAULT_RULE, TODAY_RULE);
    }

    // ------------------------------------------------------------ F6b: report only (no weight)

    #[test]
    fn story_19_2f_f6b_is_reported_and_judges_nothing() {
        let rows = l6b_rows(CANDIDATE);
        let can_fail: Vec<&L6bRow> = rows.iter().filter(|r| r.strategy != "hop").collect();
        assert_eq!((rows.len(), can_fail.len()), (408, 216));
        let broken = can_fail.iter().filter(|r| agc_difficulty_lab::pass_lines_2e::l6b_broken(r.excess())).count();
        println!("{} F6b (report): {broken} of 216 rows that can fail are beyond the honest hopper plus 4", CANDIDATE.name());
    }

    // ------------------------------------------------------------ F7: early issuance

    fn f7_line(rule: Rule) {
        let mut cells = vec![];
        for cycles in F7_CYCLES_JUDGED {
            for drop in HOP_DROPS {
                for phase in HOP_PHASES {
                    cells.push(repeated_hop(rule, drop, phase, cycles));
                }
            }
        }
        assert_eq!(cells.len(), 48);
        let broken = cells.iter().filter(|c| !l7_passes(c.peak_lead)).count();
        let worst = cells.iter().max_by(|a, b| a.peak_lead.total_cmp(&b.peak_lead)).expect("cells");
        println!("{}: worst {}", rule.name(), worst.describe());
        assert!(broken == 0, "{}: {broken} of 48 cells are over {L7_MAX_LEAD_BLOCKS} blocks ahead of schedule; worst: {}", rule.name(), worst.describe());
    }

    rows! { f7_line:
        story_19_2f_f7_early_issuance_candidate => CANDIDATE;
        story_19_2f_f7_early_issuance_default => DEFAULT_RULE;
        story_19_2f_f7_early_issuance_today => TODAY_RULE;
    }

    // ------------------------------------------------------------ F8: long stays to 3,000, on the tail

    fn f8_line(rule: Rule) {
        let runs = l8_runs(rule);
        assert_eq!(runs.len(), 3 * 8 * 2 * 2 * 5);
        for s in dw_summary(&runs) {
            println!("{} {s}", rule.name());
        }
        println!("{}: {}", rule.name(), tail_describe(&runs));
        let broken: Vec<&DwRun> = runs.iter().filter(|r| !tail_run_passes(r)).collect();
        assert!(broken.is_empty(), "{}: {}; worst: {}", rule.name(), tail_describe(&runs), dw_worst(&broken));
    }

    rows! { f8_line:
        story_19_2f_f8_long_stays_tail_candidate => CANDIDATE;
        #[ignore = "RED: 206 of 480 long-stay runs fail the tail bar; shortest failing stay 700 (control)"]
        story_19_2f_f8_long_stays_tail_default => DEFAULT_RULE;
        #[ignore = "RED: 240 of 480 long-stay runs fail the tail bar; shortest failing stay 600 (control)"]
        story_19_2f_f8_long_stays_tail_today => TODAY_RULE;
    }

    // ------------------------------------------------------------ F8x: the first failing published stay is longer than the default's

    #[test]
    fn story_19_2f_f8x_the_candidate_fails_later_than_the_default() {
        let (c, d) = (first_failing_by_share(CANDIDATE, true), first_failing_by_share(DEFAULT_RULE, true));
        println!("first failing published stay under the tail bar, shares 0.90 / 0.95 / 0.99: candidate {c:?}; default {d:?}");
        for i in 0..3 {
            assert!(f8x_longer(c[i], d[i]), "share index {i}: candidate {:?} is not longer than the default's {:?}", c[i], d[i]);
        }
    }

    // ------------------------------------------------------------ F9: early release without the 1,440 ceiling

    fn f9_line(rule: Rule) {
        let rows = f9_rows(rule);
        assert_eq!(rows.len(), 3 * 2 * F9_SEEDS as usize);
        let worst = rows.iter().max_by(|a, b| a.worst_wait_secs.total_cmp(&b.worst_wait_secs)).expect("rows");
        let broken = rows.iter().filter(|r| !r.passes()).count();
        let censored = rows.iter().filter(|r| !r.ended_by_honest_depth).count();
        println!("{}: {broken} of {} rows fail ({censored} censored); worst {}", rule.name(), rows.len(), worst.describe());
        assert!(broken == 0, "{}: {broken} of {} rows fail ({censored} censored); worst: {}", rule.name(), rows.len(), worst.describe());
    }

    rows! { f9_line:
        story_19_2f_f9_early_release_candidate => CANDIDATE;
        #[ignore = "RED: 40 of 120 rows fail; worst 95th percentile 75.66 h at 736 blocks (control)"]
        story_19_2f_f9_early_release_default => DEFAULT_RULE;
        #[ignore = "RED: 120 of 120 rows fail; worst 95th percentile 18498.04 h at 90 blocks (control)"]
        story_19_2f_f9_early_release_today => TODAY_RULE;
    }

    // ------------------------------------------------------------ F12: the anchor against the DR-2 line

    fn f12_line((rule, yard): (Rule, Rule)) {
        let broken = f12(rule, yard);
        for b in &broken {
            println!("{} {b}", rule.name());
        }
        assert!(broken.is_empty(), "{} against {}: {} of 8 gap runs break the DR-2 line; first: {}", rule.name(), yard.name(), broken.len(), broken[0]);
    }

    rows! { f12_line:
        #[ignore = "RED: 8 of 8 gap runs break the DR-2 line; gap 0 s: 1822 in the first hour (r0 92)"]
        story_19_2f_f12_candidate_against_today => (CANDIDATE, TODAY_RULE);
        #[ignore = "RED: 8 of 8 gap runs break the DR-2 line; gap 0 s: 1822 in the first hour (cap_1010 643)"]
        story_19_2f_f12_candidate_against_the_default => (CANDIDATE, DEFAULT_RULE);
        #[ignore = "RED: 8 of 8 gap runs break the DR-2 line; gap 0 s: 643 in the first hour (r0 92) (control)"]
        story_19_2f_f12_default_against_today => (DEFAULT_RULE, TODAY_RULE);
    }

    // ------------------------------------------------------------ F14: DW-1305

    fn f14_line(rule: Rule) {
        let rows = l14_rows(rule);
        assert_eq!(rows.len(), 75);
        let broken = rows.iter().filter(|r| !l14_passes(r.mean_block_secs)).count();
        let worst = rows.iter().max_by(|a, b| a.mean_block_secs.total_cmp(&b.mean_block_secs)).expect("rows");
        println!("{}: slowest {worst:?}", rule.name());
        assert!(broken == 0, "{}: {broken} of {} runs are over {L14_MAX_MEAN_SECS} s; slowest {worst:?}", rule.name(), rows.len());
    }

    rows! { f14_line:
        story_19_2f_f14_lying_minority_candidate => CANDIDATE;
        #[ignore = "RED: 15 of 75 runs over 61.2 s; slowest 62.64 s (control)"]
        story_19_2f_f14_lying_minority_default => DEFAULT_RULE;
        #[ignore = "RED: 45 of 75 runs over 61.2 s; slowest 64.22 s (control)"]
        story_19_2f_f14_lying_minority_today => TODAY_RULE;
    }
}
