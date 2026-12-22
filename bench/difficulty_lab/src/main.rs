//! Prints the laboratory's tables (the figures of `RESULTS.md`). `cargo run --release --no-default-features`.
use agc_difficulty_lab::*;

fn main() {
    // `-- 19.2f` prints Story 19.2f's tables alone
    if std::env::args().any(|a| a == "19.2f") {
        story_19_2f();
        return;
    }
    // `-- 19.2e` prints Story 19.2e's tables alone
    if std::env::args().any(|a| a == "19.2e") {
        story_19_2e();
        return;
    }
    // `-- 19.2d` prints Story 19.2d's tables alone
    if std::env::args().any(|a| a == "19.2d") {
        story_19_2d();
        return;
    }
    let c = Constants::mainnet();
    println!("constants in force (node MainNet, height 0): {c:?}");
    println!("reward {} AGC a block", reward_agc_per_block());
    println!("\nL4 steady state: mean block time {:.2} s (target {})", steady_state_mean(30_000, 7), c.target_time);
    println!("\nL1 DR-2 (10 MH/s)");
    for gap in [0u64, 3600, 86_400, 63 * 86_400] {
        let r = dr2(gap, MINER_10MHS);
        println!("  gap {:>8} s: {:>6} blocks at floor, {:>6} in all, in {:.2} h (honest {:.0}); {} in the first hour (extra coin {:.2} M AGC); extra coin over the attack {:.2} M AGC; refused stamps {}",
            r.gap_secs, r.blocks_at_floor, r.blocks_total, r.real_hours, r.honest_blocks, r.blocks_first_hour, r.extra_coin_first_hour / 1e6, r.extra_coin / 1e6, r.refused_stamps);
    }
    println!("\nL2 DR-9 (mean block time, 200,000 blocks)");
    for ppt in [10u32, 100, 200, 150] {
        println!("  share {:>4.1} %: {:.2} s", ppt as f64 / 10.0, dr9_mean_block_time(ppt, 200_000, 11));
    }
    let mut w = c;
    for limit in [540u64, 300] {
        w.future_time_limit = limit;
        println!("  what-if, limit {limit} s (lab model only): share 10 %: {:.2} s", dr9_with(w, 100, 200_000, 11));
    }
    println!("  the limit in force, 10 % share, by seed:");
    for seed in [11u64, 1, 2, 3, 42] {
        println!("    seed {seed:>2}: {:.2} s", dr9_mean_block_time(100, 200_000, seed));
    }
    println!("\nL3 DR-10");
    for f in [100.0, 1000.0] {
        let r = dr10(f);
        println!("  {}x: first block {:.1} min, ten blocks {:.2} h, under 2 min after {:.1} h ({:.2} days)", f, r.first_block_min, r.ten_blocks_h, r.hours_to_under_2_min, r.hours_to_under_2_min / 24.0);
    }
    story_19_1();
    story_19_2b();
    story_19_2d();
    story_19_2e();
    story_19_2f();
}

/// The tables of Story 19.1.
fn story_19_1() {
    let c = Constants::mainnet();
    println!("\nS1 the hopping miner (base {LAUNCH_HASHRATE} H/s, {HOP_CYCLES} cycles, exact solves)");
    for drop in HOP_DROPS {
        for phase in HOP_PHASES {
            let r = hop(drop, phase);
            println!("  {drop:>5}x {phase:>3} blocks: worst first block {:.2} h; worst slow stretch while hopping {:.2} h; left for good {:.2} h; mean block {:.1} s; refused stamps {}",
                r.worst_first_block_secs / 3600.0, r.worst_slow_stretch_secs / 3600.0, r.left_for_good_secs / 3600.0, r.mean_block_secs, r.refused_stamps);
        }
    }
    println!("\nS2 stall and recovery (same hashrate returns, true stamps)");
    for s in STALLS_SECS {
        let r = stall_recovery(s);
        println!("  stall {s:>6} s: first block {:.1} s; mean of the next {} blocks {:.2} s; shortest {:.1} s, longest {:.1} s; refused stamps {}",
            r.first_block_secs, c.window, r.mean_block_secs, r.shortest_block_secs, r.longest_block_secs, r.refused_stamps);
    }
    println!("\nS3 stall, then back-dated catch-up (miner = multiple x the settled hashrate)");
    for s in STALLS_SECS {
        for k in [1u32, 10, 100] {
            let r = stall_backdate(s, k);
            println!("  stall {s:>6} s, {k:>3}x: window {:.2} h; back-dated {} blocks, true stamps {}, schedule {:.0}; gain over true {}; refused stamps {}",
                r.window_secs / 3600.0, r.blocks_backdated, r.blocks_true, r.blocks_schedule, r.gain_over_true(), r.refused_stamps);
        }
    }
    println!("\nS4 upward ramps over one window, true stamps");
    for f in RAMPS {
        let r = ramp(f);
        println!("  {f:>4}x: ramp {:.2} h; expected block at its end {:.2} s; {} blocks more to catch up; {:.0} blocks over schedule; refused stamps {}",
            r.ramp_secs / 3600.0, r.block_secs_at_ramp_end, r.blocks_to_catch_up, r.extra_blocks, r.refused_stamps);
    }
    println!("\nS5 launch sweep at the floor, true stamps, exact solves");
    for h in LAUNCH_SWEEP {
        let r = launch(h);
        println!("  {h:>13} H/s: {} blocks in the first hour ({:+.0} against schedule); longest block {:.1} s; last window mean {:.1} s; refused stamps {}",
            r.blocks_first_hour, r.over_schedule_first_hour, r.longest_block_secs, r.last_window_mean_secs, r.refused_stamps);
    }
    println!("\nS6 a minority alternating limit and median+1 stamps (seed 11, {STAMP_RUN_BLOCKS} blocks)");
    for ppt in SWEEP_SHARES_PPT {
        let r = alternating(ppt, STAMP_RUN_BLOCKS, 11);
        println!("  share {:>4.1} %: {:.2} s; refused stamps {}", ppt as f64 / 10.0, r.mean_block_secs, r.refused_stamps);
    }
    println!("\nS7 the 240 s sweep (a copy of the constants), seeds {SWEEP_SEEDS:?}");
    let line = c.target_time as f64 * 1.02;
    for ppt in SWEEP_SHARES_PPT {
        let m = sweep_240s(ppt);
        println!("  share {:>4.1} %: {m:.2?}", ppt as f64 / 10.0);
        if ppt == 100 {
            let worst = m.iter().cloned().fold(0.0, f64::max);
            let best = m.iter().cloned().fold(f64::INFINITY, f64::min);
            println!("  margin of the 10 % figure under the {line:.1} s line: {:.3} to {:.3} s", line - worst, line - best);
        }
    }
    println!("\nS8 the selective stamper (limit only after a solve longer than 2 T), 240 s copy, seeds {SWEEP_SEEDS:?}");
    for ppt in SWEEP_SHARES_PPT {
        let r = SWEEP_SEEDS.map(|s| selective(at_240s(), ppt, 2.0 * c.target_time as f64, STAMP_RUN_BLOCKS, s));
        println!("  share {:>4.1} %: {:.2?}; refused stamps {:?}", ppt as f64 / 10.0, r.map(|x| x.mean_block_secs), r.map(|x| x.refused_stamps));
    }
    println!("  other meanings of \"long\" (seed 11):");
    for gap in [c.target_time, c.solve_time_cap] {
        let m = SWEEP_SHARES_PPT.map(|ppt| selective(at_240s(), ppt, gap as f64, STAMP_RUN_BLOCKS, 11).mean_block_secs);
        println!("    after a solve longer than {gap:>3} s, shares 1/10/20/33/49 %: {m:.2?}");
    }
    println!("\nS9 the selfish miner (one chain; {SELFISH_RUN_FOUND} blocks found, seed 11)");
    for gamma in [0u32, 500, 1000] {
        for a in SELFISH_SHARES_PPT {
            let r = selfish(a, gamma, SELFISH_RUN_FOUND, 11);
            println!("  alpha {:>2} %, gamma {:>3} %: share of canonical blocks {:.2} %; stale {:.2} %; {:.2} of his blocks an hour (schedule {:.2}); canonical block {:.2} s; refused stamps {}",
                a / 10, gamma / 10, r.revenue_share * 100.0, r.stale_rate * 100.0, r.selfish_blocks_per_hour, a as f64 / 1000.0 * 3600.0 / c.target_time as f64, r.canonical_block_secs, r.refused_stamps);
        }
    }
}

/// The tables of Story 19.2b: every rule of `candidates.rs`.
fn story_19_2b() {
    println!("\n================ Story 19.2b: candidate rules [SIMULATION] ================");
    let r0 = today();
    for rule in RULES {
        let n = rule.name();
        println!("\n######## {n}");
        println!("help (question 1): exact | seeds {SEEDS:?} worst (best to worst)");
        for (drop, phase) in HELP_CELLS {
            let v = help_cell(rule, drop, phase);
            let col = |f: &dyn Fn(&Hop) -> f64| {
                let hi = v[1..].iter().map(f).fold(f64::NEG_INFINITY, f64::max);
                let lo = v[1..].iter().map(f).fold(f64::INFINITY, f64::min);
                format!("{:.2} | {hi:.2} ({lo:.2} to {hi:.2})", f(&v[0]))
            };
            println!(
                "  {n} {drop:>5}x {phase:>3}: first block h {}; longest outage h {}; left for good h {}; mean block s {}; refused {}",
                col(&|h| h.worst_first_block_secs / 3600.0),
                col(&|h| h.longest_outage_secs() / 3600.0),
                col(&|h| h.left_for_good_secs / 3600.0),
                col(&|h| h.mean_block_secs),
                v.iter().map(|h| h.refused_stamps).sum::<usize>()
            );
        }
        println!("S1 all cells, exact solves: phase: first block h / longest outage h");
        for drop in HOP_DROPS {
            let row: Vec<String> = HOP_PHASES
                .iter()
                .map(|&p| {
                    let h = hop_with(with_rule(rule), drop, p, Solve::Exact, 1);
                    format!("{p}: {:.2}/{:.2} (refused {})", h.worst_first_block_secs / 3600.0, h.longest_outage_secs() / 3600.0, h.refused_stamps)
                })
                .collect();
            println!("  {n} {drop:>5}x  {}", row.join("   "));
        }
        for (title, set) in [("attack test", attacks_for(rule)), ("EXTRA rows (move no threshold)", extra_attacks_for(rule))] {
            let rows = judge(rule, &set);
            println!("{title}");
            for s in summarize(&rows) {
                println!(
                    "  {n} {:<48} runs {:>3} broken {:>3} (schedule {:>3}, per hash {:>3}, exact-solve {:>3}); worst excess {:+.1} blocks; worst per-hash x{:.4}; refused {}; range: excess {:+.1} to {:+.1}, per-hash x{:.4} to x{:.4}",
                    s.strategy, s.runs, s.broken, s.broken_schedule, s.broken_per_hash, s.broken_exact, s.worst_over_excess, s.worst_ratio, s.refused_stamps,
                    s.best_over_excess, s.worst_over_excess, s.best_ratio, s.worst_ratio
                );
                let mine = rows.iter().filter(|r| r.strategy == s.strategy);
                let by_over = mine.clone().filter(|r| r.breaks_schedule()).max_by(|a, b| a.over_excess().total_cmp(&b.over_excess()));
                let by_ratio = mine.filter(|r| r.breaks_per_hash()).max_by(|a, b| a.per_hash_ratio().unwrap_or(0.0).total_cmp(&b.per_hash_ratio().unwrap_or(0.0)));
                let coarse = rows.iter().filter(|r| r.strategy == s.strategy && !r.passes() && r.clock_is_coarse()).count();
                if coarse > 0 {
                    println!("      of the broken, {coarse} have a clock past 2^53 s");
                }
                for w in [by_over, by_ratio].into_iter().flatten() {
                    println!("      worst: {}", w.describe());
                }
            }
        }
        println!("EXTRA: a pool that stamps median + 1 for its whole phase, then leaves (exact solves)");
        for (drop, phase) in MEDIAN_CELLS {
            for seed in SEEDS {
                let r = median_stamp_departure(rule, drop, phase, seed);
                println!(
                    "  {n} MEDIAN {drop:>5}x {phase:>3} seed {seed:>2}: the pool spends {:.2} h; leaves the difficulty at {:.2} x the equilibrium of all hashrate then present; the next block takes {:.2} h",
                    r.pool_hours, r.difficulty_over_equilibrium, r.first_block_hours
                );
            }
        }
        let measured;
        let e = if rule == Rule::R0 {
            r0
        } else {
            measured = measure_earlier(rule);
            &measured
        };
        println!("earlier tables");
        println!("  {n} L1 (first hour, to catch up, refused): {:?}", e.l1.iter().map(|d| (d.blocks_first_hour, d.blocks_total, d.refused_stamps)).collect::<Vec<_>>());
        println!("  {n} L2 1/10/15/20 %: {:.2?}; 10 % on seeds {SEEDS:?}: {:.2?}", e.l2, e.l2_ten_seeds);
        println!(
            "  {n} L3 100x, 1000x (first block min, ten blocks h, back h): {:?}",
            e.l3.iter().map(|d| format!("{:.1} {:.2} {:.1}", d.first_block_min, d.ten_blocks_h, d.hours_to_under_2_min)).collect::<Vec<_>>()
        );
        println!("  {n} L4: {:.2} s", e.l4);
        println!("  {n} S2 (first block, mean, refused): {:?}", e.s2.iter().map(|r| format!("{:.1} {:.2} {}", r.first_block_secs, r.mean_block_secs, r.refused_stamps)).collect::<Vec<_>>());
        println!(
            "  {n} S3 gain over true (back-dated/true; refused): {:?}",
            e.s3.iter().map(|r| format!("{}s {}x: {} ({}/{}) r{}", r.stall_secs, r.miner_multiple, r.gain_over_true(), r.blocks_backdated, r.blocks_true, r.refused_stamps)).collect::<Vec<_>>()
        );
        println!("  {n} S4 (to catch up, over schedule, refused): {:?}", e.s4.iter().map(|r| format!("{} {:.0} {}", r.blocks_to_catch_up, r.extra_blocks, r.refused_stamps)).collect::<Vec<_>>());
        println!("  {n} S5 (first hour, longest s, refused): {:?}", e.s5.iter().map(|r| format!("{} {:.1} {}", r.blocks_first_hour, r.longest_block_secs, r.refused_stamps)).collect::<Vec<_>>());
        for (i, p) in SWEEP_SHARES_PPT.iter().enumerate() {
            println!(
                "  {n} S6 alternating {p:>3} ppt (DW-1305): {:.2?}; refused {}",
                e.s6[i].iter().map(|r| r.mean_block_secs).collect::<Vec<_>>(),
                e.s6[i].iter().map(|r| r.refused_stamps).sum::<usize>()
            );
        }
        for (i, p) in SWEEP_SHARES_PPT.iter().enumerate() {
            println!("  {n} S7 random {p:>3} ppt (DW-1305): {:.2?}", e.s7[i]);
        }
        for (i, p) in SWEEP_SHARES_PPT.iter().enumerate() {
            println!(
                "  {n} S8 selective {p:>3} ppt (DW-1305): {:.2?}; refused {}",
                e.s8[i].iter().map(|r| r.mean_block_secs).collect::<Vec<_>>(),
                e.s8[i].iter().map(|r| r.refused_stamps).sum::<usize>()
            );
        }
        let worse = worse_than_today(e, r0);
        println!("  {n} lines worse than today: {}", worse.len());
        for w in &worse {
            println!("    {w}");
        }
        for alpha in SELFISH_SHARES_PPT {
            let s = selfish_with(with_rule(rule), alpha, 0, SELFISH_RUN_FOUND, 11);
            println!(
                "  {n} S9 (reported only) alpha {alpha}, gamma 0: {:.2} of his blocks an hour, canonical block {:.2} s, refused {}",
                s.selfish_blocks_per_hour, s.canonical_block_secs, s.refused_stamps
            );
        }
    }
}

/// The tables of Story 19.2d: D-908's candidates, today's rule beside them, against the lines of `pass_lines.rs`.
fn story_19_2d() {
    use agc_difficulty_lab::pass_lines::*;
    println!("\n================ Story 19.2d: the second round [SIMULATION] ================");
    let c = Constants::mainnet();
    println!("\n---- the room's cells in the laboratory (today's rule unless named)");
    println!("Jean: a 99 % pool mining alone at median + 1, exact: stay: next honest block h (difficulty / equilibrium of all hashrate)");
    for stay in [60usize, 66, 72, 78, 84, 90, 120, 150, 200] {
        let r = dw_run(c, 99.0, stay, true, Solve::Exact, 1);
        println!("  {stay:>4}: {:.4e} h ({:.1} x); saturated {}; pool spends {:.2} h", r.next_wait_secs / 3600.0, r.over_equilibrium, r.saturated, r.pool_hours);
    }
    println!("Jean sweep1: withheld, exact: share, stay: next honest block h / pool hours");
    for f in [0.5f64, 0.55, 0.6, 0.67, 0.75, 0.8, 0.9, 0.95, 0.99] {
        let row: Vec<String> = [45usize, 60, 75, 90, 120, 180]
            .iter()
            .map(|&stay| {
                let r = dw_run(c, f / (1.0 - f), stay, true, Solve::Exact, 1);
                format!("{stay}: {:.2}/{:.2}", r.next_wait_secs / 3600.0, r.pool_hours)
            })
            .collect();
        println!("  {f:.2}  {}", row.join("  "));
    }
    println!("Jean sweep4's cells, published, random solves, 5 seeds (his: 60): share, stay: seeds with a wait over 24 h / median h");
    for (f, m) in [(0.80, 4.0), (0.90, 9.0), (0.99, 99.0)] {
        for stay in [90usize, 150, 300, 600] {
            let mut w: Vec<f64> = SEEDS.iter().map(|&s| dw_run(c, m, stay, false, Solve::Random, s).next_wait_secs / 3600.0).collect();
            w.sort_by(f64::total_cmp);
            println!("  {f:.2} {stay:>3}: {} of 5 / {:.3} h", w.iter().filter(|h| **h > 24.0).count(), w[2]);
        }
    }
    println!("Heiko: 99 % pool at median + 1, published, exact, 90/120/180 blocks on seeds {SEEDS:?}: next difficulty / equilibrium");
    for rule in [Rule::R0, Rule::RiseCap(1_050), Rule::RiseCap(1_020)] {
        for stay in [90usize, 120, 180] {
            let v: Vec<String> = SEEDS.iter().map(|&s| format!("{:.3e}", dw_run(with_rule(rule), 99.0, stay, false, Solve::Exact, s).over_equilibrium)).collect();
            println!("  {} {stay}: {v:?}", rule.name());
        }
        for (drop, phase) in [(100u32, 1_000usize), (1_000, 3_000)] {
            println!("  {} legit join {drop}x, {phase} blocks: next/eq, (block, h) reaching half: {:.4?}", rule.name(), join(rule, drop, phase));
        }
    }
    println!("Ege: one true-stamped departure: first block h / blocks over schedule in the pool phase");
    for (drop, phase) in HELP_CELLS {
        for rule in [Rule::R0, Rule::Asert(1_800), Rule::Asert(3_600), Rule::Asert(7_200)] {
            let (h, over) = one_departure(rule, drop, phase);
            println!("  {drop} {phase} {:?}: {h:.2} / {over:.1}", rule);
        }
    }
    println!("Ege: DW-1912 under ASERT, 99 % pool 90 blocks, winners on seeds {SEEDS:?}: (difficulty / equilibrium, next block h)");
    for rule in [Rule::R0, Rule::Asert(1_800), Rule::Asert(3_600), Rule::Asert(7_200)] {
        let v: Vec<String> = SEEDS.iter().map(|&s| dw_run(with_rule(rule), 99.0, 90, false, Solve::Exact, s)).map(|r| format!("({:.2}, {:.2})", r.over_equilibrium, r.next_wait_secs / 3600.0)).collect();
        println!("  {rule:?}: {v:?}");
    }

    println!("Heiko rec: published 99x, 90 blocks, exact: (seed, difficulty / equilibrium, first honest block h, back, days)");
    for seed in SEEDS {
        let r = dw_run(c, 99.0, 90, false, Solve::Exact, seed);
        println!("  ({seed}, {:.4e}, {:.1}, {:?})", r.over_equilibrium, r.next_wait_secs / 3600.0, r.back_hours.map(|h| (h / 24.0 * 10.0).round() / 10.0));
    }
    println!("Ege dr10: 400 pool blocks, then the base: (first block h, back h, blocks)");
    for drop in [100u32, 1_000] {
        for rule in [Rule::R0, Rule::Asert(3_600), Rule::Asert(14_400)] {
            let (a, b, n) = pool_then_base(rule, drop);
            println!("  {drop} {rule:?}: ({a:.1}, {b:.1}, {n})");
        }
    }
    println!("Ege perhash: a pool phase's blocks per hash under ASERT, against today's");
    for (drop, phase) in [(1_000u32, 90usize), (10_000, 180), (100, 30)] {
        let v: Vec<String> = [1_800u64, 3_600, 7_200].iter().map(|&t| format!("({t}, {:.2})", phase_per_hash(Rule::Asert(t), drop, phase) / phase_per_hash(Rule::R0, drop, phase))).collect();
        println!("  {drop} {phase}: {v:?}");
    }
    println!("Ege sweep: published, 20 winner draws: share, stay: median, 19th of 20, max of difficulty / equilibrium");
    for (share, m) in [(0.9, 9.0), (0.95, 19.0), (0.99, 99.0)] {
        for stay in [60usize, 90, 120, 180] {
            let mut v: Vec<f64> = (0..20).map(|s| dw_run(c, m, stay, false, Solve::Exact, s).over_equilibrium).collect();
            v.sort_by(f64::total_cmp);
            println!("  {share} {stay}: {:.2} {:.1} {:.1}", v[10], v[18], v[19]);
        }
    }
    println!("Jean sweep4: published, random solves, seeds 1 to 60: share, stay: % of seeds with a wait of 24 h or more / median wait h / median pool h");
    for (share, m) in [(0.80, 4.0), (0.90, 9.0), (0.96, 24.0), (0.99, 99.0)] {
        for stay in [90usize, 150, 300, 600] {
            let runs: Vec<DwRun> = (1..=60).map(|s| dw_run(c, m, stay, false, Solve::Random, s)).collect();
            let mid = |f: &dyn Fn(&DwRun) -> f64| {
                let mut v: Vec<f64> = runs.iter().map(f).collect();
                v.sort_by(f64::total_cmp);
                v[30]
            };
            let big = runs.iter().filter(|r| r.next_wait_secs >= 86_400.0).count() as f64 / 0.6;
            println!("  {share:.2} {stay:>3}: {big:>4.0} % / {:.3e} / {:.3e}", mid(&|r| r.next_wait_secs / 3600.0), mid(&|r| r.pool_hours));
        }
    }
    for (stay, n) in [(90usize, 1_000u64), (150, 1_000)] {
        let big = (1..=n).filter(|&s| dw_run(c, 24.0, stay, false, Solve::Random, s).next_wait_secs >= 86_400.0).count();
        println!("  0.96 {stay} on seeds 1 to {n}: {:.1} %", 100.0 * big as f64 / n as f64);
    }
    println!("Jean ruleD: rule D's first wait after a 99 % withheld branch (run as d6_one, whose first block is rule D's), exact");
    for stay in [90usize, 120, 150, 200] {
        println!("  {stay}: {:.2} h", dw_run(with_rule(Rule::OneBlockGap(6)), 99.0, stay, true, Solve::Exact, 1).next_wait_secs / 3600.0);
    }
    println!("ASERT, integer form against the f64 reference: worst relative difference {:.3e}", asert_worst_error());

    println!("\n---- every rise cap from 1.001 to 1.050 under which every DW-1912 run passes (in thousandths)");
    println!("  {:?}", (1_001u64..=1_050).filter(|pm| dw_runs(Rule::RiseCap(*pm)).iter().all(DwRun::passes)).collect::<Vec<_>>());
    println!("report only: the worst followed branch released early under a rise cap, h, at shares 0.90 / 0.95 / 0.99");
    for pm in [1_010u64, 1_011, 1_012] {
        let v: Vec<String> = pass_lines::DW_DROPS.iter().map(|&d| format!("{:.2}", worst_early_release(Rule::RiseCap(pm), d).0 / 3600.0)).collect();
        println!("  {pm}: {v:?}");
    }

    println!("\n---- the weakest rise cap under which every DW-1912 run passes (r in thousandths)");
    let closing = largest_closing_cap();
    println!("  {closing:?}");

    let r0 = today();
    let mut rules = vec![Rule::R0];
    rules.extend(ROUND2);
    rules.extend(closing.map(Rule::RiseCap));
    for rule in rules {
        let n = if Some(rule) == closing.map(Rule::RiseCap) && !ROUND2.contains(&rule) { "cap_closing" } else { rule.name() };
        println!("\n######## {n} {rule:?}");
        let runs = dw_runs(rule);
        println!("DW-1912: {} of {} runs fail", runs.iter().filter(|r| !r.passes()).count(), runs.len());
        for s in dw_summary(&runs) {
            println!("  {n} {s}");
        }
        for drop in DW_DROPS {
            let (worst, at, first) = worst_early_release(rule, drop);
            println!("  {n} [report only] withheld, released early, share {:.2}: worst followed branch leaves {:.2} h (at {at} blocks); first stay over 24 h: {first:?}", f64::from(drop - 1) / f64::from(drop), worst / 3600.0);
        }
        println!("help: exact | worst of six: first block h; longest outage h; left for good h; mean block s");
        for (drop, phase) in HELP_CELLS {
            let v = help_cell(rule, drop, phase);
            let col = |f: &dyn Fn(&Hop) -> f64| format!("{:.2} | {:.2}", f(&v[0]), v.iter().map(f).fold(f64::NEG_INFINITY, f64::max));
            println!(
                "  {n} {drop:>5}x {phase:>3}: {}; {}; {}; {}",
                col(&|h| h.worst_first_block_secs / 3600.0),
                col(&|h| h.longest_outage_secs() / 3600.0),
                col(&|h| h.left_for_good_secs / 3600.0),
                col(&|h| h.mean_block_secs)
            );
        }
        let trig = trigger_rows(rule);
        let t = trigger_report(&trig);
        println!("deliberate trigger: {t:?}");
        let mut names: Vec<&str> = vec![];
        for r in &trig {
            if !names.contains(&r.strategy) {
                names.push(r.strategy);
            }
        }
        for s in names {
            let rows: Vec<Judged> = trig.iter().filter(|r| r.strategy == s).cloned().collect();
            let t = trigger_report(&rows);
            let per_hash = rows.iter().filter_map(Judged::per_hash_ratio).filter(|x| x.is_finite()).fold(0.0, f64::max);
            // `hop` runs have two cumulative ends: count each run once, at its last
            let refused: usize = rows.iter().filter(|r| r.end != "five cycles").map(|r| r.got.refused_stamps).sum();
            println!("  {n} {s:<36} ends {:>3} broken {:>3} (whole {:>3} worst {:+.1}; 24 h {:>3} worst {:+.1}); [reported only] worst per hash x{per_hash:.3}; refused {refused}", t.runs, t.broken, t.broken_whole, t.worst_whole, t.broken_window, t.worst_window);
        }
        let fake = judge(rule, &fake_lateness_attacks());
        println!("fake lateness (whole run, blocks beyond max(0, r0) + 4):");
        for ppt in FAKE_PPT {
            let mine: Vec<String> = fake_lateness_attacks()
                .iter()
                .filter(|(_, a)| matches!(a, Attack::Limit { ppt: p } | Attack::ExtraPair { ppt: p } | Attack::ExtraForge { ppt: p } | Attack::ExtraStampAhead { ppt: p } if *p == ppt))
                .map(|(name, a)| {
                    let rows: Vec<&Judged> = fake.iter().filter(|r| r.attack == *a).collect();
                    let worst = rows.iter().map(|r| whole_run_excess(r.got.over_schedule(), r.control.over_schedule())).fold(f64::NEG_INFINITY, f64::max);
                    let broken = rows.iter().filter(|r| whole_run_excess(r.got.over_schedule(), r.control.over_schedule()) > 1e-6).count();
                    let over = rows.iter().map(|r| r.got.over_schedule()).fold(f64::NEG_INFINITY, f64::max);
                    format!("{name}: {broken}/{} worst {worst:+.1} (over schedule {over:+.1})", rows.len())
                })
                .collect();
            println!("  {n} {ppt} ppt: {}", mine.join("; "));
        }
        if rule.gap_targets().is_some() {
            println!("fork choice: (drop, phase, honest blocks one full-work block outweighs): {:?}", fc_displaced(rule));
            for w in fc_work(rule) {
                println!("  {n} work per hash, {} at {} ppt: {:.4} (r0 {:.4}) {}", w.strategy, w.ppt, w.got, w.r0, if fc_work_passes(w.got, w.r0) { "pass" } else { "FAIL" });
            }
        }
        println!("back-dating, cells worse than today: {:?}", backdating_broken(rule));
        let measured;
        let e = if rule == Rule::R0 {
            r0
        } else {
            measured = measure_earlier(rule);
            &measured
        };
        let worse = worse_than_today(e, r0);
        let s1 = s1_worse(rule);
        println!("earlier tables: {} lines worse than today (L1 to L4, S2 to S8), {} S1 lines", worse.len(), s1.len());
        for w in worse.iter().chain(&s1) {
            println!("    {w}");
        }
        println!("  {n} L2 {:.2?}; L4 {:.2}; S2 means {:.2?}", e.l2, e.l4, e.s2.iter().map(|r| r.mean_block_secs).collect::<Vec<_>>());
        println!("  {n} L3 (first block min, ten blocks h, back h): {:?}", e.l3.iter().map(|d| format!("{:.1} {:.2} {:.1}", d.first_block_min, d.ten_blocks_h, d.hours_to_under_2_min)).collect::<Vec<_>>());
        println!("  {n} S4 (to catch up, over schedule): {:?}", e.s4.iter().map(|r| format!("{}x {} {:.0}", r.factor, r.blocks_to_catch_up, r.extra_blocks)).collect::<Vec<_>>());
        println!("  {n} S5 (H/s, first hour over schedule, longest s): {:?}", e.s5.iter().map(|r| format!("{:.0e} {:+.0} {:.0}", r.hashrate, r.over_schedule_first_hour, r.longest_block_secs)).collect::<Vec<_>>());
        println!("  {n} S3 (stall, multiple, gain, back-dater's blocks): {:?}", e.s3.iter().map(|r| format!("{} {} {} {}", r.stall_secs, r.miner_multiple, r.gain_over_true(), r.blocks_backdated)).collect::<Vec<_>>());
        let (min, max) = dw1305(e);
        println!("  {n} DW-1305: fastest {min:.2} s; slowest S6 {:.2}, S7 {:.2}, S8 {:.2} s", max[0], max[1], max[2]);
        for (i, p) in SWEEP_SHARES_PPT.iter().enumerate() {
            let range = |v: Vec<f64>| format!("{:.2}-{:.2}", v.iter().cloned().fold(f64::INFINITY, f64::min), v.iter().cloned().fold(0.0, f64::max));
            println!(
                "    {n} {p:>3} ppt: S6 {} S7 {} S8 {}",
                range(e.s6[i].iter().map(|r| r.mean_block_secs).collect()),
                range(e.s7[i].clone()),
                range(e.s8[i].iter().map(|r| r.mean_block_secs).collect())
            );
        }
        for alpha in SELFISH_SHARES_PPT {
            let s = selfish_with(with_rule(rule), alpha, 0, SELFISH_RUN_FOUND, 11);
            println!("  {n} S9 (reported only) alpha {alpha}, gamma 0: {:.2} of his blocks an hour, canonical block {:.2} s", s.selfish_blocks_per_hour, s.canonical_block_secs);
        }
    }
}

/// The tables of Story 19.2e: what D-855 says is owed on the rise cap, against the lines of `pass_lines_2e.rs`.
fn story_19_2e() {
    use agc_difficulty_lab::pass_lines::*;
    use agc_difficulty_lab::pass_lines_2e::*;
    // each section says how long it took, so a slow one can be told from a stuck one
    let started = std::time::Instant::now();
    let section = |name: &str| println!("\n---- {name}   [{} s]", started.elapsed().as_secs());
    println!("\n================ Story 19.2e: the rise cap of D-855 [SIMULATION] ================");
    let with_r0: Vec<Rule> = std::iter::once(Rule::R0).chain(l8_rules()).collect();

    section("L1 DW-1912 (19.2d's cells)");
    for rule in CAP_RULES {
        let runs = dw_runs(rule);
        println!("{}: {} of {} runs fail", rule.name(), runs.iter().filter(|r| !r.passes()).count(), runs.len());
        for s in dw_summary(&runs) {
            println!("  {} {s}", rule.name());
        }
    }

    section("L2 fake lateness; L4 back-dating; L6 report (19.2d's line 6, against today's rule; judges nothing)");
    for rule in CAP_RULES {
        let rows = judge(rule, &fake_lateness_attacks());
        let excess = |r: &Judged| whole_run_excess(r.got.over_schedule(), r.control.over_schedule());
        let broken: Vec<&Judged> = rows.iter().filter(|r| excess(r) > 1e-6).collect();
        println!(
            "{} L2: {} of {} fail, worst {:+.1} beyond; first: {:?}",
            rule.name(),
            broken.len(),
            rows.len(),
            rows.iter().map(excess).fold(f64::NEG_INFINITY, f64::max),
            broken.first().map(|r| r.describe())
        );
        let cells = backdating_broken(rule);
        println!("{} L4: {} cells worse than today", rule.name(), cells.len());
        for c in cells {
            println!("    {c}");
        }
        println!("{} L6 (report): {:?}", rule.name(), judge_trigger(rule));
    }

    section("L5 no earlier table worse");
    for rule in CAP_RULES {
        let mut worse = worse_than_today(&measure_earlier(rule), today());
        worse.extend(s1_worse(rule));
        println!("{} L5: {} lines worse than today", rule.name(), worse.len());
        for w in worse {
            println!("    {w}");
        }
    }

    section("what a leaving pool costs (1,000x and 10,000x): exact | worst of six: first block h; longest outage h");
    for rule in std::iter::once(Rule::R0).chain(CAP_RULES).chain(CAPLAG_RULES).chain(ASERT_RULES).chain(ASERT_CAP_RULES) {
        for (drop, phase) in HELP_CELLS {
            let v = help_cell(rule, drop, phase);
            let col = |f: &dyn Fn(&Hop) -> f64| format!("{:.2} | {:.2}", f(&v[0]), v.iter().map(f).fold(f64::NEG_INFINITY, f64::max));
            println!("  {} {drop:>5}x {phase:>3}: {}; {}", rule.name(), col(&|h| h.worst_first_block_secs / 3600.0), col(&|h| h.longest_outage_secs() / 3600.0));
        }
    }

    section("join costs: S4 (blocks to catch up / over schedule), S5 (first hour over schedule), DR-2 (first hour / total)");
    for rule in with_r0.clone() {
        let j = join_costs(rule);
        println!(
            "  {:<18} S4 10x/100x/1000x: {}; S5 1k..1G H/s: {}; longest S5 block s: {}; DR-2 gaps 0/1h/1d/63d: {}",
            rule.name(),
            j.ramps.iter().map(|r| format!("{}/{:.0}", r.blocks_to_catch_up, r.extra_blocks)).collect::<Vec<_>>().join(" "),
            j.launches.iter().map(|r| format!("{:+.0}", r.over_schedule_first_hour)).collect::<Vec<_>>().join(" "),
            j.launches.iter().map(|r| format!("{:.0}", r.longest_block_secs)).collect::<Vec<_>>().join(" "),
            j.dr2.iter().map(|r| format!("{}/{}", r.blocks_first_hour, r.blocks_total)).collect::<Vec<_>>().join(" "),
        );
    }

    section("L6b the trigger against an honest hopper under the SAME rule");
    for rule in std::iter::once(Rule::R0).chain(l6b_rules()).chain(ASERT_CAP_RULES) {
        let judged = if l6b_rules().contains(&rule) { "" } else { " [report only]" };
        let rows = l6b_rows(rule);
        let broken: Vec<&L6bRow> = rows.iter().filter(|r| l6b_broken(r.excess())).collect();
        let whole = rows.iter().map(|r| r.excess().0).fold(f64::NEG_INFINITY, f64::max);
        let window = rows.iter().map(|r| r.excess().1).fold(f64::NEG_INFINITY, f64::max);
        println!(
            "{}{judged}: {} of {} run ends fail; worst whole run {whole:+.1}, worst inside 24 h {window:+.1}; whole-run breaks {}, 24 h breaks {}; first: {:?}",
            rule.name(),
            broken.len(),
            rows.len(),
            rows.iter().filter(|r| r.excess().0 > 1e-6).count(),
            rows.iter().filter(|r| r.excess().1 > 1e-6).count(),
            broken.first().map(|r| r.describe())
        );
        for strategy in ["waits for the difficulty to halve", "waits for a tenth", "mines only while cheap"] {
            let mine: Vec<&L6bRow> = rows.iter().filter(|r| r.strategy == strategy).collect();
            // against each end of the honest hopper alone, for the room (phased attackers only have one hopper each)
            let against = |end: usize| {
                mine.iter()
                    .filter(|r| {
                        r.schedules.iter().map(|s| l6b_excess(&r.got, &s[end])).any(|x| !l6b_broken(x))
                    })
                    .count()
            };
            println!(
                "    {strategy}: {} of {} fail; most blocks over schedule {:+.1}; within the line against the hopper's five cycles alone {}, against its whole run alone {}",
                mine.iter().filter(|r| l6b_broken(r.excess())).count(),
                mine.len(),
                mine.iter().map(|r| r.got.over_schedule()).fold(f64::NEG_INFINITY, f64::max),
                against(0),
                against(1)
            );
        }
    }

    section("L7 repeated hopping: largest lead over schedule (line 1,440 blocks)");
    for rule in with_r0.clone() {
        let cells = l7_cells(rule);
        println!("{}: {} of {} cells over the line", rule.name(), cells.iter().filter(|c| !l7_passes(c.peak_lead)).count(), cells.len());
        for cycles in L7_CYCLES {
            let of: Vec<&Lead> = cells.iter().filter(|c| c.cycles == cycles).collect();
            let worst = of.iter().max_by(|a, b| a.peak_lead.total_cmp(&b.peak_lead)).expect("cells");
            let most = of.iter().map(|c| c.over_at_end).fold(f64::NEG_INFINITY, f64::max);
            println!("  {cycles:>2} cycles: worst {}; most blocks over schedule at a run's end {most:+.0}", worst.describe());
        }
        for c in &cells {
            println!("    [cell] {} {}", rule.name(), c.describe());
        }
    }

    section("L8 long stays");
    for rule in with_r0.clone() {
        let runs = l8_runs(rule);
        let broken: Vec<&DwRun> = runs.iter().filter(|r| !r.passes()).collect();
        println!(
            "{}: {} of {} long-stay runs fail; shortest failing stay {}; worst: {}",
            rule.name(),
            broken.len(),
            runs.len(),
            broken.iter().map(|r| r.stay).min().map_or_else(|| "none".to_string(), |s| s.to_string()),
            dw_worst(&broken)
        );
        for s in dw_summary(&runs) {
            println!("  {} {s}", rule.name());
        }
        for drop in DW_DROPS {
            let share = f64::from(drop - 1) / f64::from(drop);
            for withheld in [false, true] {
                let first = broken.iter().filter(|r| r.withheld == withheld && r.multiple as u32 == drop - 1).map(|r| r.stay).min();
                println!("  {} first failing listed stay, share {share:.2}, {}: {first:?}", rule.name(), if withheld { "withheld" } else { "published" });
            }
        }
        let long = runs.iter().filter(|r| r.pool_hours > 365.0 * 24.0).count();
        println!("  {} runs in which the pool itself needed over 365 days: {long}; longest pool time {:.3e} h", rule.name(), runs.iter().map(|r| r.pool_hours).fold(0.0, f64::max));
    }

    section("first failing published stay in steps of 10 (report), shares 0.90 / 0.95 / 0.99");
    for rule in with_r0.clone() {
        let v: Vec<Option<usize>> = DW_DROPS.iter().map(|&d| first_failing_stay(rule, d)).collect();
        println!("  {:<18} {v:?}", rule.name());
    }

    section("saturation at u64::MAX, published median + 1 stay, exact: (block, hours); arithmetic ln(u64::MAX / start) / ln r");
    for rule in [Rule::R0, Rule::RiseCap(1_001), Rule::RiseCap(1_002), Rule::RiseCap(1_005), Rule::RiseCap(1_010), Rule::RiseCap(1_012), Rule::RiseCap(1_050), Rule::Asert(3_600), Rule::Asert(14_400), Rule::AsertCap(3_600, 1_010), Rule::CapLag(1_010, 2), Rule::CapLag(1_010, 64)] {
        let v: Vec<Option<(usize, f64)>> = DW_DROPS.iter().map(|&d| saturation_stay(rule, d, 40_000)).collect();
        println!("  {rule:?}: {v:.3?}");
        if let Rule::RiseCap(pm) = rule {
            let blocks = |start: f64| (u64::MAX as f64 / start).ln() / (pm as f64 / 1000.0).ln();
            println!("    arithmetic: {:.0} blocks from the base's 6e6, {:.0} from the 6e8 of a 99 % pool's equilibrium", blocks(6e6), blocks(6e8));
        }
    }

    section("L9 early release, seeds 1 to 20, steps of 1");
    for rule in with_r0.clone() {
        let rows = l9_rows(rule);
        println!("{}: {} of {} rows wait over 24 h", rule.name(), rows.iter().filter(|r| !l9_passes(r.worst_wait_secs)).count(), rows.len());
        for drop in DW_DROPS {
            for solve in [Solve::Exact, Solve::Random] {
                let of: Vec<&Release> = rows.iter().filter(|r| r.drop == drop && r.solve == solve).collect();
                let worst = of.iter().max_by(|a, b| a.worst_wait_secs.total_cmp(&b.worst_wait_secs)).expect("rows");
                println!(
                    "  {} {} of 20 seeds over; worst {}; earliest stay over 24 h {:?}",
                    rule.name(),
                    of.iter().filter(|r| !l9_passes(r.worst_wait_secs)).count(),
                    worst.describe(),
                    of.iter().filter_map(|r| r.first_over_24h).min()
                );
            }
        }
    }

    section("L12 the genesis anchor: (first hour, blocks to catch up)");
    for gap in L12_GAPS {
        for first_true in L12_FIRST_BLOCK_TRUE {
            let show = |rule: Rule, at_first: bool| {
                let c = genesis_gap(rule, at_first, first_true, gap);
                format!("({}, {})", c.first_hour, c.total)
            };
            println!(
                "  gap {gap:>8} s, block 1 {}: r0 {}; asert_1h genesis {} block-1 {}; asert_4h genesis {} block-1 {}",
                if first_true { "true-stamped" } else { "back-dated " },
                show(Rule::R0, false),
                show(Rule::Asert(3_600), false),
                show(Rule::Asert(3_600), true),
                show(Rule::Asert(14_400), false),
                show(Rule::Asert(14_400), true)
            );
        }
    }
    for rule in ASERT_RULES {
        for at_first in [false, true] {
            let broken = l12_broken(rule, at_first);
            println!("  {} anchor at {}: {} of 8 break the line; first: {:?}", rule.name(), if at_first { "block 1" } else { "genesis" }, broken.len(), broken.first());
        }
    }

    section("ASERT: the difficulty form the rules run against the published target form (report)");
    let max_target = primitive_types::U256::MAX / primitive_types::U256::from(600_000u64);
    let mut worst = 0.0f64;
    for tau in L11_HALF_LIVES {
        let mut ahead = L11_FROM_HALF_LIVES * i128::from(tau);
        while ahead <= L11_TO_HALF_LIVES * i128::from(tau) {
            for d0 in [6_000_000u64, 600_000_000, 60_000_000_000] {
                // the target form's next target for the same step, read back as a difficulty
                let target = asert_target(primitive_types::U256::MAX / primitive_types::U256::from(d0), 60 - ahead, 0, 60, tau, max_target);
                let as_difficulty = (primitive_types::U256::MAX / target).low_u64() as f64;
                let ours = asert_difficulty(d0, ahead, tau, 600_000, u64::MAX) as f64;
                if as_difficulty < 1e18 && ours > 600_000.0 * 1.01 {
                    worst = worst.max((ours - as_difficulty).abs() / as_difficulty);
                }
            }
            ahead += 7;
        }
    }
    println!("  worst relative difference {worst:.3e}; difficulty form against f64: {:.3e} (not the test)", asert_worst_error());

    section("L14 DW-1305: mean block time with a lying minority (bar 61.2 s)");
    for rule in std::iter::once(Rule::R0).chain(CAP_RULES).chain(ASERT_RULES) {
        let rows = l14_rows(rule);
        let worst = rows.iter().max_by(|a, b| a.mean_block_secs.total_cmp(&b.mean_block_secs)).expect("rows");
        let min = rows.iter().map(|r| r.mean_block_secs).fold(f64::INFINITY, f64::min);
        println!("{}: {} of {} over 61.2 s; fastest {min:.2}; slowest {worst:?}", rule.name(), rows.iter().filter(|r| !l14_passes(r.mean_block_secs)).count(), rows.len());
        for ppt in SWEEP_SHARES_PPT {
            let of: Vec<f64> = rows.iter().filter(|r| r.ppt == ppt).map(|r| r.mean_block_secs).collect();
            println!("  {} {ppt:>3} ppt: {:.2} to {:.2} s", rule.name(), of.iter().copied().fold(f64::INFINITY, f64::min), of.iter().copied().fold(0.0, f64::max));
        }
    }
    section("done");
}

/// The tables of Story 19.2f: ASERT 4 h plus the 1.010 cap, anchored at block 1, beside the cap alone and today's rule.
fn story_19_2f() {
    use agc_difficulty_lab::pass_lines::DW_DROPS;
    use agc_difficulty_lab::pass_lines_2e::{l14_passes, l6b_broken, l7_passes};
    use agc_difficulty_lab::pass_lines_2f::*;
    let started = std::time::Instant::now();
    let section = |name: &str| println!("\n---- {name}   [{} s]", started.elapsed().as_secs());
    println!("\n================ Story 19.2f: the third round [SIMULATION] ================");
    println!("candidate {}, default {}, today {}", CANDIDATE.name(), DEFAULT_RULE.name(), TODAY_RULE.name());
    let mut verdicts: Vec<String> = vec![];
    let mut material: Vec<&str> = vec![];
    let mut verdict = |line: &'static str, red: bool, against: &str, is_material: bool, note: String| {
        verdicts.push(format!(
            "{line:<4} {:<4} {against:<6} {:<12} {note}",
            if red { "RED" } else { "PASS" },
            if is_material { "MATERIAL" } else { "not material" }
        ));
        if is_material {
            material.push(line);
        }
    };

    section("F1 DW-1912's 210 runs, tail bar");
    let mut scores = vec![];
    for rule in TABLE_RULES {
        let runs = dw_runs(rule);
        println!("{}: {}", rule.name(), tail_describe(&runs));
        for s in dw_summary(&runs) {
            println!("  {} {s}", rule.name());
        }
        scores.push(tail_score(&runs));
    }
    let red = scores[0].failing > 0;
    verdict("F1", red, against_default(scores[0], scores[1]).word(), material_absolute(red), format!("failing runs: candidate {}, cap {}, today {}", scores[0].failing, scores[1].failing, scores[2].failing));

    section("F2 fake lateness (72 runs), both yardsticks");
    let of = |rule: Rule, yard: Rule| {
        let (score, first, runs) = f2(rule, yard);
        println!("{} against {}: {} of {runs} fail, worst {:+.1} blocks beyond; first: {first:?}", rule.name(), yard.name(), score.failing, score.worst);
        score
    };
    let (ct, cd, dt) = (of(CANDIDATE, TODAY_RULE), of(CANDIDATE, DEFAULT_RULE), of(DEFAULT_RULE, TODAY_RULE));
    verdict("F2", ct.failing > 0, against_default(ct, dt).word(), material_yardstick(ct.failing > 0, cd.failing > 0), format!("failing: candidate vs today {}, candidate vs cap {}, cap vs today {}", ct.failing, cd.failing, dt.failing));

    section("F4 back-dating, both yardsticks");
    let of = |rule: Rule, yard: Rule| {
        let v = f4(rule, yard);
        println!("{} against {}: {} cells worse", rule.name(), yard.name(), v.len());
        for c in &v {
            println!("    {c}");
        }
        Score { failing: v.len(), worst: 0.0 }
    };
    let (ct, cd, dt) = (of(CANDIDATE, TODAY_RULE), of(CANDIDATE, DEFAULT_RULE), of(DEFAULT_RULE, TODAY_RULE));
    verdict("F4", ct.failing > 0, against_default(ct, dt).word(), material_yardstick(ct.failing > 0, cd.failing > 0), format!("cells: candidate vs today {}, candidate vs cap {}, cap vs today {}", ct.failing, cd.failing, dt.failing));

    section("F5 no earlier table worse, both yardsticks");
    let (got_c, got_d) = (measure_earlier(CANDIDATE), measure_earlier(DEFAULT_RULE));
    let of = |name: &str, v: Vec<String>| {
        println!("{name}: {} lines worse", v.len());
        for w in &v {
            println!("    {w}");
        }
        Score { failing: v.len(), worst: 0.0 }
    };
    let ct = of("candidate against today", f5(CANDIDATE, &got_c, TODAY_RULE, today()));
    let cd = of("candidate against the cap", f5(CANDIDATE, &got_c, DEFAULT_RULE, &got_d));
    let dt = of("cap against today", f5(DEFAULT_RULE, &got_d, TODAY_RULE, today()));
    verdict("F5", ct.failing > 0, against_default(ct, dt).word(), material_yardstick(ct.failing > 0, cd.failing > 0), format!("lines: candidate vs today {}, candidate vs cap {}, cap vs today {}", ct.failing, cd.failing, dt.failing));

    section("F6b report only (no weight): rows that can fail, of 216");
    for rule in TABLE_RULES {
        let rows = l6b_rows(rule);
        let can: Vec<&L6bRow> = rows.iter().filter(|r| r.strategy != "hop").collect();
        println!(
            "{}: {} of {} beyond the honest hopper plus 4; worst whole run {:+.1}, worst inside 24 h {:+.1}",
            rule.name(),
            can.iter().filter(|r| l6b_broken(r.excess())).count(),
            can.len(),
            can.iter().map(|r| r.excess().0).fold(f64::NEG_INFINITY, f64::max),
            can.iter().map(|r| r.excess().1).fold(f64::NEG_INFINITY, f64::max)
        );
    }

    section("F7 repeated hopping: largest lead over schedule (line 1,440; 100 cycles reported only)");
    let mut scores = vec![];
    for rule in TABLE_RULES {
        let mut score = Score { failing: 0, worst: 0.0 };
        let reported = rule != TODAY_RULE;
        for cycles in F7_CYCLES_JUDGED.into_iter().chain(reported.then_some(F7_CYCLES_REPORT)) {
            let cells: Vec<Lead> = HOP_DROPS.into_iter().flat_map(|d| HOP_PHASES.into_iter().map(move |p| (d, p))).map(|(d, p)| repeated_hop(rule, d, p, cycles)).collect();
            let worst = cells.iter().max_by(|a, b| a.peak_lead.total_cmp(&b.peak_lead)).expect("cells");
            let most = cells.iter().map(|c| c.over_at_end).fold(f64::NEG_INFINITY, f64::max);
            let over = cells.iter().filter(|c| !l7_passes(c.peak_lead)).count();
            println!("  {} {cycles:>3} cycles: {over} of 16 over; worst {}; most over schedule at a run's end {most:+.0}", rule.name(), worst.describe());
            if cycles != F7_CYCLES_REPORT {
                score.failing += over;
                score.worst = score.worst.max(worst.peak_lead);
            }
        }
        scores.push(score);
    }
    let red = scores[0].failing > 0;
    verdict("F7", red, against_default(scores[0], scores[1]).word(), material_absolute(red), format!("worst lead (to 20 cycles): candidate {:.0}, cap {:.0}, today {:.0}", scores[0].worst, scores[1].worst, scores[2].worst));

    section("F8 long stays 600 to 3,000, tail bar");
    let mut scores = vec![];
    for rule in TABLE_RULES {
        let runs = l8_runs(rule);
        println!("{}: {}", rule.name(), tail_describe(&runs));
        for s in dw_summary(&runs) {
            println!("  {} {s}", rule.name());
        }
        scores.push(tail_score(&runs));
    }
    let red = scores[0].failing > 0;
    verdict("F8", red, against_default(scores[0], scores[1]).word(), material_absolute(red), format!("failing runs of 480: candidate {}, cap {}, today {}", scores[0].failing, scores[1].failing, scores[2].failing));

    section("F8x published stays 4,000 to 40,000 (followed = published)");
    let long_rules = [CANDIDATE, DEFAULT_RULE, Rule::Asert(14_400), TODAY_RULE];
    for rule in long_rules {
        let runs = f8x_runs(rule);
        for stay in F8X_STAYS {
            for drop in DW_DROPS {
                let of: Vec<&DwRun> = runs.iter().filter(|r| r.stay == stay && r.multiple as u32 == drop - 1).collect();
                println!(
                    "  {} share {:.2} stay {stay:>6}: {} of {} fail the tail bar; saturated {}; worst mean next wait {:.3e} h",
                    rule.name(),
                    f64::from(drop - 1) / f64::from(drop),
                    of.iter().filter(|r| !tail_run_passes(r)).count(),
                    of.len(),
                    of.iter().filter(|r| r.saturated).count(),
                    of.iter().map(|r| r.next_wait_secs).fold(0.0, f64::max) / 3600.0
                );
            }
        }
    }
    section("F8x first failing published stay (tail | 19.2e's mean line), and the first block at u64::MAX (exact, seed 11; limit 40,000)");
    let mut firsts = vec![];
    for rule in long_rules {
        let (tail, mean) = (first_failing_by_share(rule, true), first_failing_by_share(rule, false));
        let sat: Vec<Option<(usize, f64)>> = DW_DROPS.iter().map(|&d| saturation_stay(rule, d, F8X_MAX_STAY)).collect();
        println!("  {:<22} shares 0.90/0.95/0.99: tail {tail:?}; mean {mean:?}; saturation (block, hours) {sat:.1?}", rule.name());
        firsts.push(tail);
    }
    let (c, d) = (firsts[0], firsts[1]);
    let red = (0..3).any(|i| !f8x_longer(c[i], d[i]));
    let sooner = (0..3).any(|i| f8x_sooner(c[i], d[i]));
    let word = if c == d {
        "EQUAL"
    } else if !sooner {
        "BETTER"
    } else {
        "WORSE"
    };
    verdict("F8x", red, word, sooner, format!("first tail-failing stay: candidate {c:?}, cap {d:?}"));

    section("F9 early release without the 1,440 ceiling (to 40,000), seeds 1 to 20");
    let mut scores = vec![];
    for rule in TABLE_RULES {
        let rows = f9_rows(rule);
        println!(
            "{}: {} of {} rows fail ({} censored); longest followed stay {}; shortest of the rows' longest followed {}",
            rule.name(),
            rows.iter().filter(|r| !r.passes()).count(),
            rows.len(),
            rows.iter().filter(|r| !r.ended_by_honest_depth).count(),
            rows.iter().map(|r| r.longest_followed).max().unwrap_or(0),
            rows.iter().map(|r| r.longest_followed).min().unwrap_or(0)
        );
        for drop in DW_DROPS {
            for solve in [Solve::Exact, Solve::Random] {
                let of: Vec<&OpenRelease> = rows.iter().filter(|r| r.drop == drop && r.solve == solve).collect();
                let worst = of.iter().max_by(|a, b| a.worst_wait_secs.total_cmp(&b.worst_wait_secs)).expect("rows");
                println!(
                    "  {} {} of 20 seeds fail; worst sits at the longest followed stay on {} of 20; worst {}",
                    rule.name(),
                    of.iter().filter(|r| !r.passes()).count(),
                    of.iter().filter(|r| r.at_stay == r.longest_followed).count(),
                    worst.describe()
                );
            }
        }
        scores.push(f9_score(&rows));
    }
    let red = scores[0].failing > 0;
    verdict("F9", red, against_default(scores[0], scores[1]).word(), material_absolute(red), format!("failing rows of 120: candidate {}, cap {}, today {}", scores[0].failing, scores[1].failing, scores[2].failing));

    section("F12 the anchor: (first hour, blocks to catch up)");
    for gap in F12_GAPS {
        for first_true in F12_FIRST_BLOCK_TRUE {
            let show = |rule: Rule| {
                let c = genesis_gap(rule, false, first_true, gap);
                format!("({}, {})", c.first_hour, c.total)
            };
            println!(
                "  gap {gap:>8} s, block 1 {}: candidate {}; cap {}; today {}; (19.2e asert_4h_cap_1010 anchored at the genesis {})",
                if first_true { "true-stamped" } else { "back-dated " },
                show(CANDIDATE),
                show(DEFAULT_RULE),
                show(TODAY_RULE),
                show(Rule::AsertCap(14_400, 1_010))
            );
        }
    }
    let of = |rule: Rule, yard: Rule| {
        let v = f12(rule, yard);
        println!("{} against {}: {} of 8 break the line", rule.name(), yard.name(), v.len());
        for c in &v {
            println!("    {c}");
        }
        Score { failing: v.len(), worst: 0.0 }
    };
    let (ct, cd, dt) = (of(CANDIDATE, TODAY_RULE), of(CANDIDATE, DEFAULT_RULE), of(DEFAULT_RULE, TODAY_RULE));
    verdict("F12", ct.failing > 0, against_default(ct, dt).word(), material_yardstick(ct.failing > 0, cd.failing > 0), format!("gap runs of 8: candidate vs today {}, candidate vs cap {}, cap vs today {}", ct.failing, cd.failing, dt.failing));

    section("F14 DW-1305: mean block time with a lying minority (bar 61.2 s)");
    let mut scores = vec![];
    for rule in TABLE_RULES {
        let rows = l14_rows(rule);
        let worst = rows.iter().map(|r| r.mean_block_secs).fold(0.0, f64::max);
        let min = rows.iter().map(|r| r.mean_block_secs).fold(f64::INFINITY, f64::min);
        let over = rows.iter().filter(|r| !l14_passes(r.mean_block_secs)).count();
        println!("{}: {over} of {} over 61.2 s; fastest {min:.2}; slowest {worst:.2}", rule.name(), rows.len());
        for ppt in SWEEP_SHARES_PPT {
            let of: Vec<f64> = rows.iter().filter(|r| r.ppt == ppt).map(|r| r.mean_block_secs).collect();
            println!("  {} {ppt:>3} ppt: {:.2} to {:.2} s", rule.name(), of.iter().copied().fold(f64::INFINITY, f64::min), of.iter().copied().fold(0.0, f64::max));
        }
        scores.push(Score { failing: over, worst });
    }
    let red = scores[0].failing > 0;
    verdict("F14", red, against_default(scores[0], scores[1]).word(), material_absolute(red), format!("slowest mean block s: candidate {:.2}, cap {:.2}, today {:.2}", scores[0].worst, scores[1].worst, scores[2].worst));

    section("join costs: S4 (blocks to catch up / over schedule), S5 (first hour over schedule), DR-2 (first hour / total)");
    for rule in TABLE_RULES {
        let j = join_costs(rule);
        println!(
            "  {:<22} S4 10x/100x/1000x: {}; S5 1k..1G H/s: {}; longest S5 block s: {}; DR-2 gaps 0/1h/1d/63d: {}",
            rule.name(),
            j.ramps.iter().map(|r| format!("{}/{:.0}", r.blocks_to_catch_up, r.extra_blocks)).collect::<Vec<_>>().join(" "),
            j.launches.iter().map(|r| format!("{:+.0}", r.over_schedule_first_hour)).collect::<Vec<_>>().join(" "),
            j.launches.iter().map(|r| format!("{:.0}", r.longest_block_secs)).collect::<Vec<_>>().join(" "),
            j.dr2.iter().map(|r| format!("{}/{}", r.blocks_first_hour, r.blocks_total)).collect::<Vec<_>>().join(" "),
        );
    }

    section("F11 the form (report; the zero-difference line is its test), and the re-anchor check");
    println!("  tau 14,400: difficulty form from f64 {:.3e}; from the vector-verified target form {:.3e}", form_distance_from_f64(14_400), form_distance_from_target_form(14_400));
    let r = reanchor_differences(CANDIDATE, LAUNCH_HASHRATE, 4_000, 1_000);
    println!("  re-anchored at block 4,000 (its solve {} s): {} of {} heights differ by more than 2e-6; worst {:.3e}; cap bound {}", r.anchor_solve_secs, r.over, r.compared, r.worst_rel, r.cap_bound);

    section("verdicts: line, PASS/RED (as the line stands), against the default, material (F10, F11 and F13 are judged by their tests)");
    for v in &verdicts {
        println!("  {v}");
    }
    println!("  material failures among the lines printed here: {material:?}");
    section("done");
}
