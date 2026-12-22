//! Story 19.2d (D-908): the second round of named rules against the pass lines of `src/pass_lines.rs`. `[CANDIDATE]` `[SIMULATION]`.
//! Run: `cargo +1.95.0 test --release --no-default-features story_19_2d_`.
//! A rule that misses a line is a RESULT: its row is `#[ignore]`d with its figure. No line is changed after a run.

mod difficulty_lab {
    use agc_difficulty_lab::pass_lines::*;
    use agc_difficulty_lab::*;

    // ------------------------------------------------------------ the verdicts, one per pass line

    /// LINE 1: every DW-1912 cell, published and withheld.
    fn dw1912(rule: Rule) {
        let runs = dw_runs(rule);
        for s in dw_summary(&runs) {
            println!("{} {s}", rule.name());
        }
        let broken: Vec<&DwRun> = runs.iter().filter(|r| !r.passes()).collect();
        assert!(broken.is_empty(), "{}: {} of {} DW-1912 runs fail; worst: {}", rule.name(), broken.len(), runs.len(), dw_worst(&broken));
    }

    /// LINE 2: the fake-lateness attack, whole-run blocks over schedule.
    fn fake_lateness(rule: Rule) {
        let rows = judge(rule, &fake_lateness_attacks());
        let broken: Vec<&Judged> = rows.iter().filter(|r| whole_run_excess(r.got.over_schedule(), r.control.over_schedule()) > 1e-6).collect();
        let worst = rows.iter().map(|r| whole_run_excess(r.got.over_schedule(), r.control.over_schedule())).fold(f64::NEG_INFINITY, f64::max);
        assert!(broken.is_empty(), "{}: {} of {} fake-lateness runs fail, worst {worst:+.1} blocks beyond; first: {}", rule.name(), broken.len(), rows.len(), broken[0].describe());
    }

    /// LINE 6 (replaces threshold 2): a miner who triggers the rule on purpose, over the whole run and inside any 24 h.
    fn trigger(rule: Rule) {
        let t = judge_trigger(rule);
        println!("{}: {t:?}", rule.name());
        assert!(
            t.broken == 0,
            "{}: {} of {} run ends fail ({} whole run, worst {:+.1} blocks beyond; {} inside 24 h, worst {:+.1}); worst: {}",
            rule.name(), t.broken, t.runs, t.broken_whole, t.worst_whole, t.broken_window, t.worst_window, t.worst
        );
    }

    /// LINE 3: fork choice by cumulative work.
    fn fork_choice(rule: Rule) {
        let displaced = fc_displaced(rule);
        let work = fc_work(rule);
        println!("{}: displaced {displaced:?}; work per hash {work:?}", rule.name());
        let d: Vec<_> = displaced.iter().filter(|x| !fc_displaced_passes(x.2)).collect();
        let w: Vec<_> = work.iter().filter(|x| !fc_work_passes(x.got, x.r0)).collect();
        assert!(d.is_empty() && w.is_empty(), "{}: one full-work block outweighs up to {} honest blocks in {} of {} cells (line {FC_MAX_DISPLACED}); work per hash over the line in {w:?}",
            rule.name(), displaced.iter().map(|x| x.2).max().unwrap_or(0), d.len(), displaced.len());
    }

    /// LINE 4: back-dating re-tested.
    fn back_dating(rule: Rule) {
        let broken = backdating_broken(rule);
        assert!(broken.is_empty(), "{}: {} back-dating cells worse than today; first: {}", rule.name(), broken.len(), broken[0]);
    }

    /// LINE 5: no earlier table regresses.
    fn no_earlier_table_worse(rule: Rule) {
        let mut worse = worse_than_today(&measure_earlier(rule), today());
        worse.extend(s1_worse(rule));
        for w in &worse {
            println!("{}: {w}", rule.name());
        }
        assert!(worse.is_empty(), "{}: {} lines worse than today; first: {}", rule.name(), worse.len(), worse[0]);
    }

    macro_rules! lines {
        ($rule:expr, $m:ident, [$(#[$d:meta])*], [$(#[$f:meta])*], [$(#[$t:meta])*], [$(#[$b:meta])*], [$(#[$e:meta])*]) => {
            mod $m {
                use super::*;
                #[test]
                $(#[$d])*
                fn story_19_2d_dw1912() {
                    dw1912($rule);
                }
                #[test]
                $(#[$f])*
                fn story_19_2d_fake_lateness() {
                    fake_lateness($rule);
                }
                #[test]
                $(#[$t])*
                fn story_19_2d_trigger() {
                    trigger($rule);
                }
                #[test]
                $(#[$b])*
                fn story_19_2d_back_dating() {
                    back_dating($rule);
                }
                #[test]
                $(#[$e])*
                fn story_19_2d_no_earlier_table_worse() {
                    no_earlier_table_worse($rule);
                }
            }
        };
    }

    // The `ignore` reasons were added AFTER the run, from its output; no line, assertion or verdict function changed (the spec's record).
    lines!(
        Rule::R0,
        r0,
        [#[ignore = "RED: 81 of 210 runs fail; worst next block 51240955760 h, saturated (published, 99x, 600 blocks)"]],
        [],
        [],
        [],
        []
    );
    lines!(
        Rule::Asert(1_800),
        asert_30m,
        [#[ignore = "RED: 30 of 210 runs fail; worst next block 18833.87 h (published, 99x, 600 blocks)"]],
        [#[ignore = "RED: 1 of 72 runs fail, worst +0.6 blocks beyond"]],
        [#[ignore = "RED: 372 of 408 run ends fail (342 whole run, worst +276.4; 287 inside 24 h, worst +2051.7)"]],
        [#[ignore = "RED: 9 cells worse than today; first: S3 stall 3600 s, 10x: 574 blocks (r0 562)"]],
        [#[ignore = "RED: 20 lines worse than today; first: L1 gap 0 s: 350 blocks in the first hour (r0 100)"]]
    );
    lines!(
        Rule::Asert(3_600),
        asert_1h,
        [],
        [],
        [#[ignore = "RED: 397 of 408 run ends fail (377 whole run, worst +601.6; 392 inside 24 h, worst +490.0)"]],
        [#[ignore = "RED: 10 cells worse than today; first: S3 stall 3600 s, 10x: 1712 blocks (r0 562)"]],
        [#[ignore = "RED: 21 lines worse than today; first: L1 gap 0 s: 602 blocks in the first hour (r0 100)"]]
    );
    lines!(
        Rule::Asert(14_400),
        asert_4h,
        [],
        [],
        [#[ignore = "RED: 403 of 408 run ends fail (379 whole run, worst +239.3; 392 inside 24 h, worst +234.9)"]],
        [#[ignore = "RED: 10 cells worse than today; first: S3 stall 3600 s, 10x: 4934 blocks (r0 562)"]],
        [#[ignore = "RED: 21 lines worse than today; first: L1 gap 0 s: 1821 blocks in the first hour (r0 100)"]]
    );
    lines!(
        Rule::RiseCap(1_050),
        cap_105,
        [#[ignore = "RED: 52 of 210 runs fail; worst next block 51240955760 h, saturated (published, 99x, 600 blocks)"]],
        [],
        [#[ignore = "RED: 142 of 408 run ends fail (0 whole run, worst -4.0; 142 inside 24 h, worst +66.8)"]],
        [#[ignore = "RED: 7 cells worse than today; first: S3 stall 3600 s, 100x: 583 blocks (r0 557)"]],
        [#[ignore = "RED: 13 lines worse than today; first: L1 gap 0 s: 201 blocks in the first hour (r0 100)"]]
    );
    lines!(
        Rule::RiseCap(1_020),
        cap_102,
        [#[ignore = "RED: 22 of 210 runs fail; worst next block 2409.63 h (published, 99x, 600 blocks)"]],
        [],
        [#[ignore = "RED: 257 of 408 run ends fail (21 whole run, worst +19.5; 245 inside 24 h, worst +77.9)"]],
        [#[ignore = "RED: 8 cells worse than today; first: S3 stall 3600 s, 100x: 660 blocks (r0 557)"]],
        [#[ignore = "RED: 17 lines worse than today; first: L1 gap 0 s: 366 blocks in the first hour (r0 100)"]]
    );
    lines!(
        Rule::MedianGap(12),
        dmed_12,
        [#[ignore = "RED: 1 of 210 runs fail; worst next block 31.14 h (withheld, 99x, 90 blocks)"]],
        [#[ignore = "RED: 9 of 72 runs fail, worst +30.1 blocks beyond"]],
        [#[ignore = "RED: 177 of 792 run ends fail (157 whole run, worst +49.1; 98 inside 24 h, worst +39.9)"]],
        [],
        [#[ignore = "RED: 3 lines worse than today; first: S2 stall 86400 s: mean 53.36 s"]]
    );
    lines!(
        Rule::MedianGap(20),
        dmed_20,
        [#[ignore = "RED: 1 of 210 runs fail; worst next block 44.45 h (withheld, 99x, 90 blocks)"]],
        [],
        [#[ignore = "RED: 26 of 792 run ends fail (12 whole run, worst +9.0; 14 inside 24 h, worst +3.4)"]],
        [],
        [#[ignore = "RED: 2 lines worse than today; first: S2 stall 86400 s: mean 53.36 s"]]
    );
    lines!(
        Rule::StampGapCap2(6),
        d6_cap2,
        [],
        [#[ignore = "RED: 31 of 72 runs fail, worst +609.0 blocks beyond"]],
        [#[ignore = "RED: 27 of 792 run ends fail (21 whole run, worst +6.2; 6 inside 24 h, worst +2.4)"]],
        [],
        [#[ignore = "RED: 5 lines worse than today; first: S5 100 kH/s: first hour +8 (r0 +4)"]]
    );
    lines!(
        Rule::ClampedGap(30),
        e_clamp,
        [],
        [#[ignore = "RED: 66 of 72 runs fail, worst +120.3 blocks beyond"]],
        [#[ignore = "RED: 683 of 792 run ends fail (315 whole run, worst +117.3; 619 inside 24 h, worst +115.5)"]],
        [#[ignore = "RED: 7 cells worse than today; first: S3 stall 86400 s, 10x: 2252 blocks (r0 2086)"]],
        [#[ignore = "RED: 26 lines worse than today; first: L1 gap 0 s: 118 blocks in the first hour (r0 100)"]]
    );
    lines!(
        Rule::OneBlockGap(6),
        d6_one,
        [],
        [#[ignore = "RED: 1 of 72 runs fail, worst +5.0 blocks beyond"]],
        [#[ignore = "RED: 19 of 792 run ends fail (18 whole run, worst +2.2; 1 inside 24 h, worst +1.5)"]],
        [],
        [#[ignore = "RED: 38 lines worse than today; first: L2 10 %: 61.26 s (line 61.20)"]]
    );

    // fork choice: every rule that reads the candidate's own stamp, with 19.2b's two as well (they were never run)

    macro_rules! forks {
        ($($rule:expr => $(#[$a:meta])* $name:ident;)*) => {
            const FORK_CHOICE_TESTED: &[Rule] = &[$($rule),*];
            $(
            #[test]
            $(#[$a])*
            fn $name() {
                fork_choice($rule);
            }
            )*
        };
    }

    forks! {
        Rule::MedianGap(12) =>
            #[ignore = "RED: one full-work block outweighs up to 10409 honest blocks, 4 of 4 cells (line 1)"]
            story_19_2d_dmed_12_fork_choice;
        Rule::MedianGap(20) =>
            #[ignore = "RED: one full-work block outweighs up to 9634 honest blocks, 4 of 4 cells (line 1)"]
            story_19_2d_dmed_20_fork_choice;
        Rule::StampGapCap2(6) =>
            #[ignore = "RED: one full-work block outweighs up to 11590 honest blocks, 4 of 4 cells (line 1)"]
            story_19_2d_d6_cap2_fork_choice;
        Rule::ClampedGap(30) =>
            #[ignore = "RED: one full-work block outweighs up to 50 honest blocks, 2 of 4 cells (line 1)"]
            story_19_2d_e_clamp_fork_choice;
        Rule::OneBlockGap(6) =>
            #[ignore = "RED: one full-work block outweighs up to 6014 honest blocks, 4 of 4 cells (line 1)"]
            story_19_2d_d6_one_fork_choice;
        Rule::StampGap(6) =>
            #[ignore = "RED: one full-work block outweighs up to 8385 honest blocks, 4 of 4 cells (line 1)"]
            story_19_2d_r3_g6_fork_choice;
        Rule::StampGap(30) =>
            #[ignore = "RED: one full-work block outweighs up to 2281 honest blocks, 4 of 4 cells (line 1)"]
            story_19_2d_r3_g30_fork_choice;
    }

    #[test]
    fn story_19_2d_every_stamp_reading_rule_has_a_fork_choice_test() {
        for rule in ROUND2.into_iter().filter(|r| r.gap_targets().is_some()) {
            assert!(FORK_CHOICE_TESTED.contains(&rule), "{} has no fork-choice test", rule.name());
        }
    }
}
