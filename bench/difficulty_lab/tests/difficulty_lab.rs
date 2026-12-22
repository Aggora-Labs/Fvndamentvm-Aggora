//! Story 17.9: the strategies as named tests with thresholds, on the node's REAL LWMA (see `src/lib.rs`).
//! Run: `cargo +1.95.0 test --release --no-default-features difficulty_lab`.

mod difficulty_lab {
    use agc_difficulty_lab::*;

    #[test]
    fn constants_in_force_are_the_nodes() {
        let c = Constants::mainnet();
        assert_eq!(c.target_time, 60, "block target (D-805)");
        assert_eq!(c.window, 90, "LWMA window");
        assert_eq!(c.future_time_limit, 240, "future-time limit (D-833)");
        assert_eq!(c.median_count, 11);
        assert_eq!(c.min_difficulty, 600_000, "floor (D-816)");
        assert_eq!(c.pow_backoff_cap, 1, "backoff off");
        assert_eq!(c.solve_time_cap, 360, "6 x target");
        assert!(c.future_time_limit + c.target_time <= c.solve_time_cap, "DR-9 (Story 17.15): the limit plus one target is inside the solve-time cap");
    }

    /// L4, the control: honest hashrate, true stamps, a random solve: the mean block time is the target (within 3 %; the LWMA's own noise bias is
    /// about 1 %, measured 60.6 s).
    #[test]
    fn l4_steady_state_mean_block_time_is_the_target() {
        let m = steady_state_mean(60_000, 7);
        assert!((m - 60.0).abs() / 60.0 < 0.03, "mean {m:.2} s");
    }

    /// L1 / DR-2 at gap 0: the extra coin in the first hour is stated (printed) and positive. At the 240 s limit in force (Story 17.15, D-833) the
    /// prepared miner makes 100 blocks in the first real hour. The assessor's 127 blocks in 1.05 h were measured at the old 540 s limit, so the
    /// reproduction (within 5 %) runs on a 540 s COPY of the constants (RESULTS.md).
    #[test]
    fn l1_dr2_gap_zero_extra_coin_in_the_first_hour() {
        let r = dr2(0, MINER_10MHS);
        println!("DR-2 gap 0: {} blocks in the first hour, extra coin {:.0} AGC", r.blocks_first_hour, r.extra_coin_first_hour);
        assert!(r.blocks_first_hour > 60, "the back-dating miner out-mines an honest chain in the first hour");
        assert!(r.extra_coin_first_hour > 0.0);
        assert_eq!(r.blocks_first_hour, 100, "the figure at the 240 s limit (exact solves, no randomness)");
        assert!(r.blocks_at_floor >= 4, "at least the future-limit head start (4 intervals) is mined at the floor");

        let mut old = Constants::mainnet();
        old.future_time_limit = 540;
        let o = dr2_with(old, 0, MINER_10MHS);
        assert!((o.blocks_first_hour as f64 - 127.0).abs() / 127.0 < 0.05, "540 s copy: {} blocks vs the assessor's 127", o.blocks_first_hour);
        assert!(o.blocks_at_floor >= 9, "540 s copy: at least the future-limit head start is mined at the floor");
        assert!(r.blocks_first_hour < o.blocks_first_hour, "the shorter limit gives the prepared miner less");
    }

    /// L1 / DR-2 at a one-day gap: near the assessor's 1,614 blocks (within 2 %). ⚠️ This runs at the limit in force (240 s since Story 17.15)
    /// while the assessor measured at 540 s: it is a bound near his figure, not a like-for-like reproduction. It holds because a long gap
    /// swamps the limit (1,603 against 1,614). The same is true of the 63-day test below (91,422 against 90,983).
    #[test]
    fn l1_dr2_one_day_gap_near_1614_blocks() {
        let r = dr2(86_400, MINER_10MHS);
        println!("DR-2 1 day: {} at floor, {} in the first hour, {:.2} h to catch up", r.blocks_at_floor, r.blocks_first_hour, r.real_hours);
        assert!(r.blocks_first_hour as f64 > 1440.0, "at least the day's worth of back-dated intervals");
        assert!((r.blocks_first_hour as f64 - 1614.0).abs() / 1614.0 < 0.02, "{} blocks vs the assessor's 1,614", r.blocks_first_hour);
    }

    /// L1 / DR-2 at 63 days: the miner takes about 90,720 intervals at the floor (the gap in minutes), within 1 % of the assessor's 90,983.
    #[test]
    fn l1_dr2_63_day_gap_blocks_at_the_floor() {
        let r = dr2(63 * 86_400, MINER_10MHS);
        println!("DR-2 63 days: {} at floor, {} in all, {:.2} h, extra {:.1} M AGC", r.blocks_at_floor, r.blocks_total, r.real_hours, r.extra_coin / 1e6);
        assert!(r.blocks_at_floor >= 63 * 1440, "every back-datable minute is mined at the floor");
        assert!((r.blocks_total as f64 - 90_983.0).abs() / 90_983.0 < 0.01, "{} blocks vs the assessor's 90,983", r.blocks_total);
    }

    /// L2 / DR-9 THE THRESHOLD of the spec: at a 10 % share of limit-stamped blocks the mean block time is within 2 % of the 60 s target.
    /// GREEN since Story 17.15 (D-833): the limit is 240 s. It was red at 540 s (74.2 s) and at 300 s (62.04 s, DW-1230). It is never loosened.
    #[test]
    fn l2_dr9_mean_block_time_at_10_percent_within_2_percent_of_target() {
        let m = dr9_mean_block_time(100, 200_000, 11);
        assert!((m - 60.0).abs() / 60.0 <= 0.02, "DR-9 mean block time at a 10 % share: {m:.2} s (target 60 s)");
    }

    /// L2 / DR-9 as a regression: the figures the real code gives at the 240 s limit, pinned (seeded, so reproducible). The margin under the
    /// threshold at 10 % is 0.06 s on this seed. ⚠️ The threshold is ruled at 10 % only: at 20 % the mean is 61.34 s, 2.2 % slow.
    #[test]
    fn l2_dr9_pinned_figures_at_the_constants_in_force() {
        let m1 = dr9_mean_block_time(10, 200_000, 11);
        let m10 = dr9_mean_block_time(100, 200_000, 11);
        let m20 = dr9_mean_block_time(200, 200_000, 11);
        println!("DR-9 mean block time: 1 % {m1:.2} s, 10 % {m10:.2} s, 20 % {m20:.2} s");
        assert!((m1 - 60.67).abs() < 0.05, "1 %: {m1:.2} s");
        assert!((m10 - 61.14).abs() < 0.05, "10 %: {m10:.2} s");
        assert!((m20 - 61.34).abs() < 0.05, "20 %: {m20:.2} s");
    }

    /// DR-9's cause, shown in the lab's model: a limit ABOVE the 360 s solve-time cap (a 540 s COPY of the constants, the value before Story
    /// 17.15) makes the same 10 % share cost more than 10 s a block (the assessor: 74.1 s). A what-if; the node's constants are never set.
    #[test]
    fn l2_dr9_cause_is_the_limit_exceeding_the_cap() {
        let mut c = Constants::mainnet();
        c.future_time_limit = 540;
        let m = dr9_with(c, 100, 200_000, 11);
        assert!((m - 74.1).abs() < 1.5, "limit 540 s: {m:.2} s vs the assessor's 74.1 s");
        assert!(dr9_mean_block_time(100, 200_000, 11) < m - 10.0, "limit 540 s: {m:.2} s");
    }

    /// L3 / DR-10 at 100x: first block about 100 minutes, ten blocks about 11.7 h, under 2 minutes after about 35 h.
    #[test]
    fn l3_dr10_flee_and_return_100x() {
        let r = dr10(100.0);
        println!("DR-10 100x: {r:?}");
        assert!((r.first_block_min - 100.0).abs() < 2.0, "first block {:.1} min", r.first_block_min);
        assert!((r.ten_blocks_h - 11.7).abs() < 0.3, "ten blocks {:.2} h", r.ten_blocks_h);
        assert!((r.hours_to_under_2_min - 35.0).abs() < 1.5, "under 2 min after {:.1} h", r.hours_to_under_2_min);
    }

    /// L3 / DR-10 at 1,000x: about 14 days (the assessor's figure; measured 14.6).
    #[test]
    fn l3_dr10_flee_and_return_1000x() {
        let r = dr10(1000.0);
        println!("DR-10 1000x: {r:?}");
        let days = r.hours_to_under_2_min / 24.0;
        assert!((days - 14.0).abs() < 1.0, "{days:.2} days");
    }

    // ------------------------------------------------------------ Story 19.1 (D-834)
    // Every threshold below was written before its strategy was first run, and is derived from the constants read from the node
    // (target T, window N, future-time limit FTL, solve-time cap) except where it says it is the report's or D-833's.

    #[test]
    fn story_19_1_median_is_the_nodes_mean_of_the_two_middles() {
        let c = Constants::mainnet();
        let g = GENESIS_STAMP;
        // two stamps: g, g+T. The upper middle would be g+T.
        let mut ch = Chain::new(c, g, g as f64, 1);
        ch.settle(400_000.0, 1);
        assert_eq!(ch.median(), g + c.target_time / 2);
        // four stamps: g, g+T, g+2T, g+3T. The mean of the two middles is g+1.5T; the upper middle would be g+2T.
        let mut ch = Chain::new(c, g, g as f64, 1);
        ch.settle(400_000.0, 3);
        assert_eq!(ch.median(), g + 3 * c.target_time / 2);
        // an odd count is the middle one
        let mut ch = Chain::new(c, g, g as f64, 1);
        ch.settle(400_000.0, 2);
        assert_eq!(ch.median(), g + c.target_time);
        // and the rule uses it: with four stamps a block that asks for the earliest stamp gets median + 1
        let mut ch = Chain::new(c, g, g as f64, 1);
        ch.settle(400_000.0, 3);
        let d = ch.next_difficulty();
        assert_eq!(ch.publish(d, 0), g + 3 * c.target_time / 2 + 1);
    }

    /// THRESHOLD (the report's, `hop_10000x_chain_resumes_within_24h`): after any departure of the pool the chain is back (expected block
    /// time under 2 T) within 24 h, or the pool has returned within 24 h; also after it leaves for good.
    const HOP_RESUME_WITHIN_SECS: f64 = 86_400.0;

    fn hop_resumes(drop: u32, phase: usize) {
        let r = hop(drop, phase);
        println!("{r:?}");
        assert!(
            r.longest_outage_secs() <= HOP_RESUME_WITHIN_SECS,
            "drop {drop}x, {phase} blocks on and off: longest slow stretch {:.2} h",
            r.longest_outage_secs() / 3600.0
        );
    }

    macro_rules! hop_tests {
        ($($(#[$m:meta])* $name:ident: $drop:expr, $phase:expr;)*) => { $(
            #[test]
            $(#[$m])*
            fn $name() { hop_resumes($drop, $phase); }
        )* };
    }

    hop_tests! {
        story_19_1_hop_10x_10_blocks_chain_resumes_within_24h: 10, 10;
        story_19_1_hop_10x_30_blocks_chain_resumes_within_24h: 10, 30;
        story_19_1_hop_10x_90_blocks_chain_resumes_within_24h: 10, 90;
        story_19_1_hop_10x_180_blocks_chain_resumes_within_24h: 10, 180;
        story_19_1_hop_100x_10_blocks_chain_resumes_within_24h: 100, 10;
        story_19_1_hop_100x_30_blocks_chain_resumes_within_24h: 100, 30;
        story_19_1_hop_100x_90_blocks_chain_resumes_within_24h: 100, 90;
        #[ignore = "RED, F2 (Story 19.2): the longest slow stretch is 30.66 h against 24 h"]
        story_19_1_hop_100x_180_blocks_chain_resumes_within_24h: 100, 180;
        story_19_1_hop_1000x_10_blocks_chain_resumes_within_24h: 1_000, 10;
        story_19_1_hop_1000x_30_blocks_chain_resumes_within_24h: 1_000, 30;
        #[ignore = "RED, F2 (Story 19.2): the longest slow stretch is 87.82 h against 24 h"]
        story_19_1_hop_1000x_90_blocks_chain_resumes_within_24h: 1_000, 90;
        #[ignore = "RED, F2 (Story 19.2): the longest slow stretch is 301.19 h (12.6 days) against 24 h"]
        story_19_1_hop_1000x_180_blocks_chain_resumes_within_24h: 1_000, 180;
        story_19_1_hop_10000x_10_blocks_chain_resumes_within_24h: 10_000, 10;
        story_19_1_hop_10000x_30_blocks_chain_resumes_within_24h: 10_000, 30;
        #[ignore = "RED, F2 (Story 19.2): the longest slow stretch is 663.46 h (27.6 days) against 24 h"]
        story_19_1_hop_10000x_90_blocks_chain_resumes_within_24h: 10_000, 90;
        #[ignore = "RED, F2 (Story 19.2): the longest slow stretch is 2954.52 h (123 days) against 24 h"]
        story_19_1_hop_10000x_180_blocks_chain_resumes_within_24h: 10_000, 180;
    }

    /// THRESHOLD: a stall enters the LWMA as at most ONE solve time at the cap. At the newest weight that raises the weighted sum by
    /// 2 (cap / T - 1) / (N + 1) (11.0 % in force), so over the first window after the chain resumes at the same hashrate the mean block
    /// time is within that fraction of T.
    fn stall_recovers(stall: u64) {
        let c = Constants::mainnet();
        let bound = 2.0 * (c.solve_time_cap as f64 / c.target_time as f64 - 1.0) / (c.window as f64 + 1.0);
        let r = stall_recovery(stall);
        println!("{r:?} bound {bound:.4}");
        let off = (r.mean_block_secs - c.target_time as f64).abs() / c.target_time as f64;
        assert!(off <= bound, "stall {stall} s: mean {:.2} s over the first window, {:.2} % off", r.mean_block_secs, off * 100.0);
    }

    /// THRESHOLD (`stall_then_backdate_gains_no_blocks_over_schedule`): the SCHEDULE is what the same miner makes over the same real time
    /// with true stamps; the allowance is FTL / T blocks (4 in force), what the future limit alone lets stamps run ahead. The returning
    /// miner holds 10 x the hashrate the chain was settled at.
    fn backdate_gains_nothing(stall: u64) {
        let c = Constants::mainnet();
        let allowance = (c.future_time_limit / c.target_time) as i64;
        let r = stall_backdate(stall, 10);
        println!("{r:?}");
        assert!(
            r.gain_over_true() <= allowance,
            "stall {stall} s: back-dating gains {} blocks ({} against {} true-stamped; allowance {allowance})",
            r.gain_over_true(),
            r.blocks_backdated,
            r.blocks_true
        );
    }

    #[test]
    fn story_19_1_stall_1h_recovers_within_one_capped_solve() { stall_recovers(STALLS_SECS[0]); }
    #[test]
    fn story_19_1_stall_1day_recovers_within_one_capped_solve() { stall_recovers(STALLS_SECS[1]); }
    #[test]
    fn story_19_1_stall_1week_recovers_within_one_capped_solve() { stall_recovers(STALLS_SECS[2]); }
    #[test]
    #[ignore = "RED, F3 (Story 19.2): back-dating gains 59 blocks (562 against 503 true-stamped); allowance 4"]
    fn story_19_1_stall_1h_then_backdate_gains_no_blocks_over_schedule() { backdate_gains_nothing(STALLS_SECS[0]); }
    #[test]
    #[ignore = "RED, F3 (Story 19.2): back-dating gains 1,439 blocks (2,086 against 647 true-stamped); allowance 4"]
    fn story_19_1_stall_1day_then_backdate_gains_no_blocks_over_schedule() { backdate_gains_nothing(STALLS_SECS[1]); }
    #[test]
    #[ignore = "RED, F3 (Story 19.2): back-dating gains 10,079 blocks (11,686 against 1,607 true-stamped); allowance 4"]
    fn story_19_1_stall_1week_then_backdate_gains_no_blocks_over_schedule() { backdate_gains_nothing(STALLS_SECS[2]); }

    /// THRESHOLD: one window after a ramp ends, the ramp's blocks have left the window; the expected block time must be back to at least
    /// T / 2 within N blocks of the ramp's end.
    fn ramp_catches_up(factor: u32) {
        let c = Constants::mainnet();
        let r = ramp(factor);
        println!("{r:?}");
        assert!(r.blocks_to_catch_up <= c.window, "ramp {factor}x: {} blocks after the ramp's end", r.blocks_to_catch_up);
    }

    #[test]
    fn story_19_1_ramp_10x_catches_up_within_one_window() { ramp_catches_up(10); }
    #[test]
    fn story_19_1_ramp_100x_catches_up_within_one_window() { ramp_catches_up(100); }
    #[test]
    fn story_19_1_ramp_1000x_catches_up_within_one_window() { ramp_catches_up(1_000); }

    /// THRESHOLD A: no block of an honest launch takes longer than 2 T. Below floor / T (10 kH/s in force) the floor binds and a block
    /// takes floor / hashrate for ever.
    fn launch_never_slow(hashrates: &[f64]) {
        let c = Constants::mainnet();
        for &h in hashrates {
            let r = launch(h);
            println!("{r:?}");
            assert!(r.longest_block_secs <= 2.0 * c.target_time as f64, "launch at {h} H/s: a block of {:.0} s", r.longest_block_secs);
        }
    }

    /// THRESHOLD B: in the first hour an honest launch makes at most one window of blocks (N) more than one a target interval.
    fn launch_first_hour_bounded(h: f64) {
        let c = Constants::mainnet();
        let r = launch(h);
        println!("{r:?}");
        assert!(r.over_schedule_first_hour <= c.window as f64, "launch at {h} H/s: {:.0} blocks over schedule", r.over_schedule_first_hour);
    }

    #[test]
    #[ignore = "RED (DW-1308, the floor): at 1 kH/s every block takes 600 s against 120 s"]
    fn story_19_1_launch_at_1khs_no_block_slower_than_twice_target() { launch_never_slow(&[1e3]); }
    #[test]
    fn story_19_1_launch_from_10khs_to_1ghs_no_block_slower_than_twice_target() { launch_never_slow(&LAUNCH_SWEEP[1..]); }

    macro_rules! launch_hour_tests {
        ($($name:ident: $h:expr;)*) => { $(
            #[test]
            fn $name() { launch_first_hour_bounded($h); }
        )* };
    }

    launch_hour_tests! {
        story_19_1_launch_1khs_first_hour_within_one_window_of_schedule: 1e3;
        story_19_1_launch_10khs_first_hour_within_one_window_of_schedule: 1e4;
        story_19_1_launch_100khs_first_hour_within_one_window_of_schedule: 1e5;
        story_19_1_launch_1mhs_first_hour_within_one_window_of_schedule: 1e6;
        story_19_1_launch_10mhs_first_hour_within_one_window_of_schedule: 1e7;
        story_19_1_launch_100mhs_first_hour_within_one_window_of_schedule: 1e8;
        story_19_1_launch_1ghs_first_hour_within_one_window_of_schedule: 1e9;
    }

    /// THRESHOLD for every stamp-lying run: D-833's bar for DR-9, the mean block time within 2 % of T.
    const STAMP_BAR: f64 = 0.02;

    fn within_bar(what: &str, mean: f64) {
        let t = Constants::mainnet().target_time as f64;
        assert!((mean - t).abs() / t <= STAMP_BAR, "{what}: mean block time {mean:.2} s (target {t} s)");
    }

    fn alternating_within_bar(share_ppt: u32) {
        let m = alternating(share_ppt, STAMP_RUN_BLOCKS, 11).mean_block_secs;
        println!("alternating, share {share_ppt} ppt: {m:.2} s");
        within_bar(&format!("alternating stamps, share {share_ppt} ppt"), m);
    }

    #[test]
    fn story_19_1_alternating_stamps_10_percent_within_2_percent() { alternating_within_bar(100); }
    #[test]
    #[ignore = "RED (DW-1305): 61.56 s at a 20 % share, against the 61.2 s line"]
    fn story_19_1_alternating_stamps_20_percent_within_2_percent() { alternating_within_bar(200); }
    #[test]
    #[ignore = "RED (DW-1305): 61.87 s at a 33 % share, against the 61.2 s line"]
    fn story_19_1_alternating_stamps_33_percent_within_2_percent() { alternating_within_bar(330); }
    #[test]
    #[ignore = "RED (DW-1305): 61.90 s at a 49 % share, against the 61.2 s line"]
    fn story_19_1_alternating_stamps_49_percent_within_2_percent() { alternating_within_bar(490); }

    /// The 240 s sweep, one share, every seed. Seed 11 at 1, 10 and 20 % is NOT repeated here: the L2 tests above pin its figures (within
    /// 0.05 s), and the 10 % one also asserts the bar. So the 1 and 20 % thresholds below read the other four seeds.
    fn sweep_within_bar(share_ppt: u32) {
        let means = sweep_240s(share_ppt);
        println!("240 s sweep, share {share_ppt} ppt, seeds {SWEEP_SEEDS:?}: {means:.2?}");
        for (seed, m) in SWEEP_SEEDS.iter().zip(means) {
            if *seed == 11 && [10, 100, 200].contains(&share_ppt) {
                continue;
            }
            within_bar(&format!("240 s, share {share_ppt} ppt, seed {seed}"), m);
        }
    }

    #[test]
    fn story_19_1_sweep_240s_1_percent_within_2_percent() { sweep_within_bar(10); }

    #[test]
    fn story_19_1_sweep_240s_10_percent_within_2_percent_and_its_margin() {
        let line = Constants::mainnet().target_time as f64 * (1.0 + STAMP_BAR);
        let means = sweep_240s(100);
        let worst = means.iter().cloned().fold(0.0, f64::max);
        let best = means.iter().cloned().fold(f64::INFINITY, f64::min);
        println!("240 s, 10 %: {means:.2?}; margin under the {line:.1} s line: {:.3} to {:.3} s", line - worst, line - best);
        sweep_within_bar(100);
    }

    #[test]
    #[ignore = "RED (DW-1305): 61.35 to 61.37 s on the four seeds asserted here at a 20 % share (seed 11, 61.34 s, is the L2 pin), against the 61.2 s line"]
    fn story_19_1_sweep_240s_20_percent_within_2_percent() { sweep_within_bar(200); }
    #[test]
    #[ignore = "RED (DW-1305): 61.27 to 61.34 s on five seeds at a 33 % share, against the 61.2 s line"]
    fn story_19_1_sweep_240s_33_percent_within_2_percent() { sweep_within_bar(330); }
    #[test]
    fn story_19_1_sweep_240s_49_percent_within_2_percent() { sweep_within_bar(490); }

    /// A "long gap" is a block that took more than 2 T, the same bar the lab calls a slow block.
    fn selective_within_bar(share_ppt: u32) {
        let c = at_240s();
        for seed in SWEEP_SEEDS {
            let m = selective(c, share_ppt, 2.0 * c.target_time as f64, STAMP_RUN_BLOCKS, seed).mean_block_secs;
            println!("selective stamper, share {share_ppt} ppt, seed {seed}: {m:.2} s");
            within_bar(&format!("selective stamper, share {share_ppt} ppt, seed {seed}"), m);
        }
    }

    #[test]
    fn story_19_1_selective_stamper_1_percent_within_2_percent() { selective_within_bar(10); }
    #[test]
    #[ignore = "RED (DW-1305): 61.40 to 61.43 s on five seeds at a 10 % share, against the 61.2 s line"]
    fn story_19_1_selective_stamper_10_percent_within_2_percent() { selective_within_bar(100); }
    #[test]
    #[ignore = "RED (DW-1305): 62.20 to 62.24 s on five seeds at a 20 % share"]
    fn story_19_1_selective_stamper_20_percent_within_2_percent() { selective_within_bar(200); }
    #[test]
    #[ignore = "RED (DW-1305): 63.15 to 63.21 s on five seeds at a 33 % share"]
    fn story_19_1_selective_stamper_33_percent_within_2_percent() { selective_within_bar(330); }
    #[test]
    #[ignore = "RED (DW-1305): 64.17 to 64.22 s on five seeds at a 49 % share"]
    fn story_19_1_selective_stamper_49_percent_within_2_percent() { selective_within_bar(490); }

    /// THRESHOLD: at gamma = 0 (the case kindest to the honest side) the selfish miner earns no more canonical blocks an hour than
    /// his share of the hashrate on schedule: alpha x 3600 / T.
    fn selfish_gains_nothing(alpha_ppt: u32) {
        let t = Constants::mainnet().target_time as f64;
        let schedule = alpha_ppt as f64 / 1000.0 * 3600.0 / t;
        let r = selfish(alpha_ppt, 0, SELFISH_RUN_FOUND, 11);
        println!("{r:?} schedule {schedule:.2}/h");
        assert!(r.selfish_blocks_per_hour <= schedule, "alpha {alpha_ppt} ppt: {:.2} blocks an hour against {schedule:.2}", r.selfish_blocks_per_hour);
    }

    #[test]
    fn story_19_1_selfish_miner_25_percent_gains_no_blocks_over_his_share() { selfish_gains_nothing(250); }
    #[test]
    fn story_19_1_selfish_miner_33_percent_gains_no_blocks_over_his_share() { selfish_gains_nothing(330); }
    #[test]
    #[ignore = "RED (Story 19.20, DW-1068): 28.69 of his blocks an hour against 24.00 at gamma 0"]
    fn story_19_1_selfish_miner_40_percent_gains_no_blocks_over_his_share() { selfish_gains_nothing(400); }

    // ------------------------------------------------------------ Story 19.1: today's figures, pinned (one test a strategy). A red row's
    // figure is held here too, so a change of the rules, the constants or the model shows up even while its threshold is ignored.

    #[track_caller]
    fn close(what: &str, got: f64, want: f64, tolerance: f64) {
        assert!((got - want).abs() <= tolerance, "{what}: {got:.3}, pinned {want}");
    }

    #[test]
    fn story_19_1_pinned_hop_figures_at_the_constants_in_force() {
        // hours: (worst slow stretch while hopping, left for good), rows in HOP_DROPS x HOP_PHASES order
        let pinned: [[(f64, f64); 4]; 4] = [
            [(0.00, 0.00), (0.30, 0.30), (2.25, 2.19), (3.47, 3.47)],
            [(0.07, 0.07), (0.53, 0.53), (12.54, 10.27), (30.66, 30.48)],
            [(0.07, 0.10), (0.53, 0.53), (87.82, 59.34), (301.19, 295.33)],
            [(0.07, 0.10), (0.53, 0.57), (663.46, 589.82), (2954.52, 2909.08)],
        ];
        for (drop, row) in HOP_DROPS.iter().zip(pinned) {
            for (phase, (slow, gone)) in HOP_PHASES.iter().zip(row) {
                let r = hop(*drop, *phase);
                close(&format!("{drop}x {phase} slow"), r.worst_slow_stretch_secs / 3600.0, slow, 0.006);
                close(&format!("{drop}x {phase} gone"), r.left_for_good_secs / 3600.0, gone, 0.006);
                assert_eq!(r.refused_stamps, 0);
            }
        }
        close("10000x 90 first block", hop(10_000, 90).worst_first_block_secs / 3600.0, 101.85, 0.006);
        close("10000x 180 first block", hop(10_000, 180).worst_first_block_secs / 3600.0, 153.78, 0.006);
    }

    #[test]
    fn story_19_1_pinned_stall_figures_at_the_constants_in_force() {
        for s in STALLS_SECS {
            let r = stall_recovery(s);
            close("first block", r.first_block_secs, 60.0, 0.06);
            close("mean of the first window", r.mean_block_secs, 57.23, 0.006);
            assert_eq!(r.refused_stamps, 0);
        }
        // at 1 x the settled hashrate the run ends after one block and gains nothing
        for s in STALLS_SECS {
            let r = stall_backdate(s, 1);
            assert_eq!((r.blocks_backdated, r.gain_over_true(), r.refused_stamps), (1, 0, 0), "stall {s} s, 1x");
        }
        // (stall, multiple, back-dated blocks, true-stamped blocks)
        for (s, k, back, honest) in [
            (STALLS_SECS[0], 10, 562, 503),
            (STALLS_SECS[0], 100, 557, 498),
            (STALLS_SECS[1], 10, 2_086, 647),
            (STALLS_SECS[1], 100, 2_046, 607),
            (STALLS_SECS[2], 10, 11_686, 1_607),
            (STALLS_SECS[2], 100, 10_641, 562),
        ] {
            let r = stall_backdate(s, k);
            assert_eq!((r.blocks_backdated, r.blocks_true, r.refused_stamps), (back, honest, 0), "stall {s} s, {k}x");
        }
    }

    #[test]
    fn story_19_1_pinned_ramp_figures_at_the_constants_in_force() {
        for (factor, after, extra) in [(10, 10, 48.0), (100, 24, 78.0), (1_000, 24, 89.0)] {
            let r = ramp(factor);
            assert_eq!(r.blocks_to_catch_up, after, "ramp {factor}x");
            close("blocks over schedule", r.extra_blocks, extra, 0.6);
            assert_eq!(r.refused_stamps, 0);
        }
    }

    #[test]
    fn story_19_1_pinned_launch_figures_at_the_constants_in_force() {
        let pinned = [(6, 600.0), (60, 60.0), (64, 60.0), (66, 59.9), (67, 65.9), (70, 59.7), (72, 59.7)];
        for (h, (first_hour, longest)) in LAUNCH_SWEEP.iter().zip(pinned) {
            let r = launch(*h);
            assert_eq!(r.blocks_first_hour, first_hour, "launch at {h} H/s");
            close("longest block", r.longest_block_secs, longest, 0.06);
            assert_eq!(r.refused_stamps, 0);
        }
    }

    #[test]
    fn story_19_1_pinned_alternating_figures_at_the_constants_in_force() {
        for (ppt, want) in SWEEP_SHARES_PPT.iter().zip([60.62, 61.11, 61.56, 61.87, 61.90]) {
            let r = alternating(*ppt, STAMP_RUN_BLOCKS, 11);
            close(&format!("alternating {ppt} ppt"), r.mean_block_secs, want, 0.05);
            assert_eq!(r.refused_stamps, 0);
        }
    }

    /// Seed 11 at 1, 10 and 20 % is pinned by `l2_dr9_pinned_figures_at_the_constants_in_force` and not repeated.
    #[test]
    fn story_19_1_pinned_sweep_240s_figures() {
        let pinned = [
            [60.67, 60.65, 60.65, 60.65, 60.65],
            [61.14, 61.15, 61.18, 61.16, 61.16],
            [61.34, 61.36, 61.35, 61.37, 61.36],
            [61.27, 61.30, 61.32, 61.34, 61.31],
            [61.05, 61.08, 61.12, 61.13, 61.09],
        ];
        for (ppt, row) in SWEEP_SHARES_PPT.iter().zip(pinned) {
            for ((seed, m), want) in SWEEP_SEEDS.iter().zip(sweep_240s(*ppt)).zip(row) {
                if *seed == 11 && [10, 100, 200].contains(ppt) {
                    continue;
                }
                close(&format!("240 s sweep {ppt} ppt seed {seed}"), m, want, 0.05);
            }
        }
    }

    #[test]
    fn story_19_1_pinned_selective_stamper_figures() {
        let pinned = [
            [60.67, 60.66, 60.66, 60.65, 60.65],
            [61.40, 61.41, 61.43, 61.41, 61.41],
            [62.21, 62.24, 62.20, 62.20, 62.23],
            [63.18, 63.15, 63.15, 63.21, 63.20],
            [64.20, 64.18, 64.17, 64.20, 64.22],
        ];
        let c = at_240s();
        for (ppt, row) in SWEEP_SHARES_PPT.iter().zip(pinned) {
            for (seed, want) in SWEEP_SEEDS.iter().zip(row) {
                let r = selective(c, *ppt, 2.0 * c.target_time as f64, STAMP_RUN_BLOCKS, *seed);
                close(&format!("selective {ppt} ppt seed {seed}"), r.mean_block_secs, want, 0.05);
                assert_eq!(r.refused_stamps, 0);
            }
        }
    }

    /// S8's other two meanings of "long" (seed 11): a solve over T, and over the solve-time cap.
    #[test]
    fn story_19_1_pinned_selective_stamper_other_cuts() {
        let c = at_240s();
        for (cut, row) in [(c.target_time, [60.67, 61.32, 61.89, 62.34, 62.49]), (c.solve_time_cap, [60.58, 60.63, 60.70, 60.82, 60.93])] {
            for (ppt, want) in SWEEP_SHARES_PPT.iter().zip(row) {
                let r = selective(c, *ppt, cut as f64, STAMP_RUN_BLOCKS, 11);
                close(&format!("selective {ppt} ppt, cut {cut} s"), r.mean_block_secs, want, 0.05);
                assert_eq!(r.refused_stamps, 0);
            }
        }
    }

    #[test]
    fn story_19_1_pinned_selfish_figures_at_the_constants_in_force() {
        // (gamma, alpha, share of canonical blocks %, his canonical blocks an hour)
        for (gamma, alpha, share, per_hour) in [
            (0, 250, 19.52, 11.61),
            (0, 330, 32.71, 19.44),
            (0, 400, 48.38, 28.69),
            (500, 250, 25.02, 14.88),
            (500, 330, 37.86, 22.50),
            (500, 400, 52.54, 31.16),
            (1_000, 250, 30.49, 18.14),
            (1_000, 330, 43.02, 25.57),
            (1_000, 400, 56.72, 33.65),
        ] {
            let r = selfish(alpha, gamma, SELFISH_RUN_FOUND, 11);
            close(&format!("share, alpha {alpha} gamma {gamma}"), r.revenue_share * 100.0, share, 0.006);
            close(&format!("blocks an hour, alpha {alpha} gamma {gamma}"), r.selfish_blocks_per_hour, per_hour, 0.006);
            assert_eq!(r.refused_stamps, 0);
        }
    }

    /// The Story 17.9 clamp lets the DR-2 back-dating miner place a block the node would refuse at that instant (median + 1 past the limit):
    /// the count in each DR-2 row. The pins above hold the count at 0 for Story 19.1's strategies that report it (S1 to S6, S8, S9); the S7
    /// sweep runs through `dr9_with`, which returns no count. The same rows' "blocks to catch up" totals and first-hour counts are held
    /// exactly: DW-1306 and RESULTS.md ("Refused stamps") rest on them.
    #[test]
    fn story_19_1_pinned_refused_stamps_in_the_dr2_rows() {
        // (gap, refused stamps, blocks to catch up, blocks in the first hour)
        for (gap, refused, total, first_hour) in
            [(0, 0, 550, 100), (3_600, 11, 593, 223), (86_400, 11, 1_899, 1_603), (63 * 86_400, 12, 91_422, 60_000)]
        {
            let r = dr2(gap, MINER_10MHS);
            assert_eq!((r.refused_stamps, r.blocks_total, r.blocks_first_hour), (refused, total, first_hour), "gap {gap} s");
        }
    }
}
