//! Story 19.2e (D-855, DW-1916): the rise cap and its neighbours against the pass lines of `src/pass_lines_2e.rs`. `[CANDIDATE]`
//! `[SIMULATION]`. Run: `cargo +1.95.0 test --release --no-default-features story_19_2e_`. L10 and L13 are in `story_19_2e_node_window.rs`.
//! A rule that misses a line is a RESULT: its row is `#[ignore]`d with its figure. No line is changed after a run.
//! The `#[ignore]` attributes (and this sentence) were added AFTER the run, from its output; nothing else in this file changed.

mod difficulty_lab {
    use std::io::Write;
    use std::process::{Command, Stdio};

    use agc_difficulty_lab::pass_lines::*;
    use agc_difficulty_lab::pass_lines_2e::*;
    use agc_difficulty_lab::*;
    use primitive_types::U256;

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

    // ------------------------------------------------------------ L1: DW-1912 (19.2d's line 1 unchanged)

    fn l1(rule: Rule) {
        let runs = dw_runs(rule);
        for s in dw_summary(&runs) {
            println!("{} {s}", rule.name());
        }
        let broken: Vec<&DwRun> = runs.iter().filter(|r| !r.passes()).collect();
        assert_eq!(runs.len(), 210);
        assert!(broken.is_empty(), "{}: {} of {} DW-1912 runs fail; worst: {}", rule.name(), broken.len(), runs.len(), dw_worst(&broken));
    }

    rows! { l1:
        story_19_2e_l1_dw1912_cap_1010 => Rule::RiseCap(1_010);
        story_19_2e_l1_dw1912_cap_1012 => Rule::RiseCap(1_012);
    }

    // ------------------------------------------------------------ L2: fake lateness (19.2d's line 2 unchanged)

    fn l2(rule: Rule) {
        let rows = judge(rule, &fake_lateness_attacks());
        let excess = |r: &Judged| whole_run_excess(r.got.over_schedule(), r.control.over_schedule());
        let broken: Vec<&Judged> = rows.iter().filter(|r| excess(r) > 1e-6).collect();
        let worst = rows.iter().map(excess).fold(f64::NEG_INFINITY, f64::max);
        assert!(broken.is_empty(), "{}: {} of {} fake-lateness runs fail, worst {worst:+.1} blocks beyond; first: {}", rule.name(), broken.len(), rows.len(), broken[0].describe());
    }

    rows! { l2:
        #[ignore = "RED: 17 of 72 fake-lateness runs fail, worst +25.3 blocks beyond"]
        story_19_2e_l2_fake_lateness_cap_1010 => Rule::RiseCap(1_010);
        #[ignore = "RED: 8 of 72 fake-lateness runs fail, worst +18.1 blocks beyond"]
        story_19_2e_l2_fake_lateness_cap_1012 => Rule::RiseCap(1_012);
    }

    // ------------------------------------------------------------ L3 does not apply: no rule of this story reads the candidate's stamp

    #[test]
    fn story_19_2e_l3_no_rule_of_this_story_reads_the_candidates_stamp() {
        for rule in l8_rules().into_iter().chain([Rule::R0]) {
            assert_eq!(rule.gap_targets(), None, "{}", rule.name());
            assert_ne!(rule.name(), "unnamed");
            assert_ne!(rule.name(), "cap_other");
        }
    }

    // ------------------------------------------------------------ L4: back-dating (19.2d's line 4 unchanged)

    fn l4(rule: Rule) {
        let broken = backdating_broken(rule);
        for b in &broken {
            println!("{}: {b}", rule.name());
        }
        assert!(broken.is_empty(), "{}: {} back-dating cells worse than today; first: {}", rule.name(), broken.len(), broken[0]);
    }

    rows! { l4:
        #[ignore = "RED: 10 cells worse than today; DR-2 gap 0 s: 647 blocks in the first hour (r0 100)"]
        story_19_2e_l4_back_dating_cap_1010 => Rule::RiseCap(1_010);
        #[ignore = "RED: 10 cells worse than today; DR-2 gap 0 s: 555 blocks in the first hour (r0 100)"]
        story_19_2e_l4_back_dating_cap_1012 => Rule::RiseCap(1_012);
    }

    // ------------------------------------------------------------ L5: no earlier table worse (19.2d's line 5 unchanged)

    fn l5(rule: Rule) {
        let mut worse = worse_than_today(&measure_earlier(rule), today());
        worse.extend(s1_worse(rule));
        for w in &worse {
            println!("{}: {w}", rule.name());
        }
        assert!(worse.is_empty(), "{}: {} lines worse than today; first: {}", rule.name(), worse.len(), worse[0]);
    }

    rows! { l5:
        #[ignore = "RED: 17 lines worse than today; L1 gap 0 s: 647 blocks in the first hour (r0 100)"]
        story_19_2e_l5_no_earlier_table_worse_cap_1010 => Rule::RiseCap(1_010);
        #[ignore = "RED: 17 lines worse than today; L1 gap 0 s: 555 blocks in the first hour (r0 100)"]
        story_19_2e_l5_no_earlier_table_worse_cap_1012 => Rule::RiseCap(1_012);
    }

    // ------------------------------------------------------------ L6b: the trigger against an honest hopper under the same rule

    fn l6b(rule: Rule) {
        let rows = l6b_rows(rule);
        assert_eq!(rows.len(), 408);
        let broken: Vec<&L6bRow> = rows.iter().filter(|r| l6b_broken(r.excess())).collect();
        let whole = rows.iter().map(|r| r.excess().0).fold(f64::NEG_INFINITY, f64::max);
        let window = rows.iter().map(|r| r.excess().1).fold(f64::NEG_INFINITY, f64::max);
        assert!(
            broken.is_empty(),
            "{}: {} of {} run ends fail; worst whole run {whole:+.1}, worst inside 24 h {window:+.1} blocks beyond the honest hopper plus 4; first: {}",
            rule.name(), broken.len(), rows.len(), broken[0].describe()
        );
    }

    rows! { l6b:
        #[ignore = "RED: 130 of 408 run ends fail; worst +225.0 whole run, +79.0 inside 24 h"]
        story_19_2e_l6b_trigger_cap_1010 => Rule::RiseCap(1_010);
        #[ignore = "RED: 134 of 408 run ends fail; worst +419.2 whole run, +102.5 inside 24 h"]
        story_19_2e_l6b_trigger_cap_1012 => Rule::RiseCap(1_012);
        #[ignore = "RED: 124 of 408 run ends fail; worst +589.4 whole run, +397.2 inside 24 h"]
        story_19_2e_l6b_trigger_asert_1h => Rule::Asert(3_600);
        #[ignore = "RED: 84 of 408 run ends fail; worst +107.4 whole run, +33.8 inside 24 h"]
        story_19_2e_l6b_trigger_asert_4h => Rule::Asert(14_400);
        #[ignore = "RED: 143 of 408 run ends fail; worst +922.5 whole run, +791.6 inside 24 h"]
        story_19_2e_l6b_trigger_caplag_k2 => Rule::CapLag(1_010, 2);
        #[ignore = "RED: 136 of 408 run ends fail; worst +487.1 whole run, +291.3 inside 24 h"]
        story_19_2e_l6b_trigger_caplag_k4 => Rule::CapLag(1_010, 4);
        #[ignore = "RED: 131 of 408 run ends fail; worst +225.0 whole run, +79.0 inside 24 h"]
        story_19_2e_l6b_trigger_caplag_k16 => Rule::CapLag(1_010, 16);
        #[ignore = "RED: 130 of 408 run ends fail; worst +225.0 whole run, +79.0 inside 24 h"]
        story_19_2e_l6b_trigger_caplag_k64 => Rule::CapLag(1_010, 64);
    }

    // ------------------------------------------------------------ L7: early issuance under repeated hopping

    fn l7(rule: Rule) {
        let cells = l7_cells(rule);
        assert_eq!(cells.len(), 48);
        let broken: Vec<&Lead> = cells.iter().filter(|c| !l7_passes(c.peak_lead)).collect();
        let worst = cells.iter().max_by(|a, b| a.peak_lead.total_cmp(&b.peak_lead)).expect("cells");
        println!("{}: worst {}", rule.name(), worst.describe());
        assert!(broken.is_empty(), "{}: {} of {} cells are over {L7_MAX_LEAD_BLOCKS} blocks ahead of schedule; worst: {}", rule.name(), broken.len(), cells.len(), worst.describe());
    }

    rows! { l7:
        story_19_2e_l7_early_issuance_r0 => Rule::R0;
        story_19_2e_l7_early_issuance_cap_1010 => Rule::RiseCap(1_010);
        story_19_2e_l7_early_issuance_cap_1012 => Rule::RiseCap(1_012);
        story_19_2e_l7_early_issuance_asert_1h => Rule::Asert(3_600);
        story_19_2e_l7_early_issuance_asert_4h => Rule::Asert(14_400);
        story_19_2e_l7_early_issuance_caplag_k2 => Rule::CapLag(1_010, 2);
        story_19_2e_l7_early_issuance_caplag_k4 => Rule::CapLag(1_010, 4);
        story_19_2e_l7_early_issuance_caplag_k16 => Rule::CapLag(1_010, 16);
        story_19_2e_l7_early_issuance_caplag_k64 => Rule::CapLag(1_010, 64);
    }

    // ------------------------------------------------------------ L8: long stays

    fn l8(rule: Rule) {
        let runs = l8_runs(rule);
        // shares x stays x published/withheld x exact/random x five seeds
        assert_eq!(runs.len(), 3 * 8 * 2 * 2 * 5);
        for s in dw_summary(&runs) {
            println!("{} {s}", rule.name());
        }
        let broken: Vec<&DwRun> = runs.iter().filter(|r| !r.passes()).collect();
        assert!(
            broken.is_empty(),
            "{}: {} of {} long-stay runs fail; shortest failing stay {}; worst: {}",
            rule.name(), broken.len(), runs.len(), broken.iter().map(|r| r.stay).min().unwrap_or(0), dw_worst(&broken)
        );
    }

    rows! { l8:
        #[ignore = "RED: 240 of 480 long-stay runs fail; shortest failing stay 600 (control)"]
        story_19_2e_l8_long_stays_r0 => Rule::R0;
        #[ignore = "RED: 169 of 480 long-stay runs fail; shortest failing stay 800"]
        story_19_2e_l8_long_stays_cap_1010 => Rule::RiseCap(1_010);
        #[ignore = "RED: 195 of 480 long-stay runs fail; shortest failing stay 700"]
        story_19_2e_l8_long_stays_cap_1012 => Rule::RiseCap(1_012);
        #[ignore = "RED: 202 of 480 long-stay runs fail; shortest failing stay 700"]
        story_19_2e_l8_long_stays_asert_1h => Rule::Asert(3_600);
        #[ignore = "RED: 52 of 480 long-stay runs fail; shortest failing stay 2600"]
        story_19_2e_l8_long_stays_asert_4h => Rule::Asert(14_400);
        #[ignore = "RED: 2 of 480 long-stay runs fail; stay 800, share 0.99, next block up to 30.78 h"]
        story_19_2e_l8_long_stays_asert_1h_cap_1010 => Rule::AsertCap(3_600, 1_010);
        story_19_2e_l8_long_stays_asert_4h_cap_1010 => Rule::AsertCap(14_400, 1_010);
        story_19_2e_l8_long_stays_caplag_k2 => Rule::CapLag(1_010, 2);
        story_19_2e_l8_long_stays_caplag_k4 => Rule::CapLag(1_010, 4);
        story_19_2e_l8_long_stays_caplag_k16 => Rule::CapLag(1_010, 16);
        #[ignore = "RED: 90 of 480 long-stay runs fail; shortest failing stay 2000"]
        story_19_2e_l8_long_stays_caplag_k64 => Rule::CapLag(1_010, 64);
    }

    // ------------------------------------------------------------ L9: early release, 20 seeds, steps of 1

    /// Judged on the caps, on every rule that passes L8, and on `r0` as the control that must fail; otherwise the figures are printed only.
    fn l9(rule: Rule) {
        let judged = rule == Rule::R0 || CAP_RULES.contains(&rule) || l8_runs(rule).iter().all(DwRun::passes);
        let rows = l9_rows(rule);
        assert_eq!(rows.len(), 3 * 2 * L9_SEEDS as usize);
        let worst = rows.iter().max_by(|a, b| a.worst_wait_secs.total_cmp(&b.worst_wait_secs)).expect("rows");
        let broken = rows.iter().filter(|r| !l9_passes(r.worst_wait_secs)).count();
        println!("{} judged {judged}: {broken} of {} over the line; worst {}", rule.name(), rows.len(), worst.describe());
        assert!(!judged || broken == 0, "{}: {broken} of {} (share, solve, seed) rows wait over 24 h; worst: {}", rule.name(), rows.len(), worst.describe());
    }

    rows! { l9:
        #[ignore = "RED: 120 of 120 rows wait over 24 h from 78 blocks; worst 6174.80 h (control)"]
        story_19_2e_l9_early_release_r0 => Rule::R0;
        #[ignore = "RED: 7 of 120 rows wait over 24 h; worst 25.26 h (share 0.99, random solves, 736 blocks)"]
        story_19_2e_l9_early_release_cap_1010 => Rule::RiseCap(1_010);
        #[ignore = "RED: 40 of 120 rows wait over 24 h; worst 32.47 h (share 0.99, random solves, 635 blocks)"]
        story_19_2e_l9_early_release_cap_1012 => Rule::RiseCap(1_012);
        story_19_2e_l9_early_release_asert_1h => Rule::Asert(3_600);
        story_19_2e_l9_early_release_asert_4h => Rule::Asert(14_400);
        story_19_2e_l9_early_release_asert_1h_cap_1010 => Rule::AsertCap(3_600, 1_010);
        story_19_2e_l9_early_release_asert_4h_cap_1010 => Rule::AsertCap(14_400, 1_010);
        story_19_2e_l9_early_release_caplag_k2 => Rule::CapLag(1_010, 2);
        story_19_2e_l9_early_release_caplag_k4 => Rule::CapLag(1_010, 4);
        story_19_2e_l9_early_release_caplag_k16 => Rule::CapLag(1_010, 16);
        story_19_2e_l9_early_release_caplag_k64 => Rule::CapLag(1_010, 64);
    }

    // ------------------------------------------------------------ L11: the integer ASERT form, bit for bit

    /// (a) every published vector.
    #[test]
    fn story_19_2e_l11_asert_target_equals_every_published_vector() {
        let text = include_str!("fixtures/asert_vectors.txt");
        let max_target = asert_bits_to_target(0x1d00ffff);
        let (mut anchor_height, mut anchor_time, mut anchor_bits) = (0i128, 0i128, 0u32);
        let (mut files, mut vectors, mut declared) = (0usize, 0usize, 0usize);
        for line in text.lines() {
            let hex = |s: &str| u32::from_str_radix(s.trim().trim_start_matches("0x"), 16).expect("nBits");
            if line.starts_with("### file ") {
                files += 1;
            } else if let Some(v) = line.strip_prefix("##   anchor height:") {
                anchor_height = v.trim().parse().expect("height");
            } else if let Some(v) = line.strip_prefix("##   anchor parent time:") {
                anchor_time = v.trim().parse().expect("time");
            } else if let Some(v) = line.strip_prefix("##   anchor nBits:") {
                anchor_bits = hex(v);
            } else if let Some(v) = line.strip_prefix("##   iterations:") {
                declared += v.trim().parse::<usize>().expect("iterations");
            } else if !line.starts_with('#') && !line.trim().is_empty() {
                let f: Vec<&str> = line.split_whitespace().collect();
                let (height, time): (i128, i128) = (f[1].parse().expect("height"), f[2].parse().expect("time"));
                let next = asert_target(asert_bits_to_target(anchor_bits), time - anchor_time, height - anchor_height, 600, 172_800, max_target);
                assert_eq!(asert_target_to_bits(next), hex(f[3]), "file {files}, iteration {}", f[0]);
                vectors += 1;
            }
        }
        assert_eq!(files, 12);
        assert_eq!(vectors, declared);
        assert!(vectors > 10_000, "{vectors}");
        println!("{vectors} published vectors in {files} files: no difference");
    }

    /// (b) the independent implementation (`tests/fixtures/asert_reference.py`, Python big integers, written from the specification text),
    /// on a grid, for the published (target) form and for the difficulty form the lab's ASERT rules run.
    #[test]
    fn story_19_2e_l11_asert_equals_the_second_implementation_on_the_grid() {
        let max_target = U256::MAX / U256::from(600_000u64);
        // anchors: targets of difficulties from the floor up, the hardest target, and an arbitrary one
        let targets: [U256; 6] = [
            max_target,
            U256::MAX / U256::from(6_000_000u64),
            U256::MAX / U256::from(600_000_000u64),
            U256::MAX / U256::from(u64::MAX),
            U256::one(),
            asert_bits_to_target(0x1802_aee8),
        ];
        let difficulties: [u64; 6] = [600_000, 6_000_000, 600_000_000, 60_000_000_000, u64::MAX, 1];
        let mut input = String::new();
        let mut want = vec![];
        for tau in L11_HALF_LIVES {
            let tau_i = i128::from(tau);
            let steps = 700i128;
            let span = (L11_TO_HALF_LIVES - L11_FROM_HALF_LIVES) * tau_i;
            // the grid, then both saturations far outside it
            let aheads = (0..=steps).map(|i| L11_FROM_HALF_LIVES * tau_i + span * i / steps + i % 7).chain([-1_000_000_000_000, 1_000_000_000_000, -300 * tau_i, 300 * tau_i]);
            for (n, ahead) in aheads.enumerate() {
                for t in targets {
                    // the specification's inputs: exponent = (time_delta - ideal * (height_delta + 1)) / halflife
                    let height_delta = (n % 50) as i128;
                    let time_delta = ahead + 60 * (height_delta + 1);
                    input.push_str(&format!("t {t:x} {time_delta} {height_delta} 60 {tau} {max_target:x}\n"));
                    want.push(format!("{:x}", asert_target(t, time_delta, height_delta, 60, tau, max_target)));
                }
                for d0 in difficulties {
                    input.push_str(&format!("d {d0} {ahead} {tau} 600000 {}\n", u64::MAX));
                    want.push(format!("{:x}", asert_difficulty(d0, ahead, tau, 600_000, u64::MAX)));
                }
            }
        }
        assert!(want.len() >= 2 * L11_MIN_GRID, "{}", want.len());
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/asert_reference.py");
        let mut child = Command::new("python3").args(["-I", script]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("python3");
        let mut stdin = child.stdin.take().expect("stdin");
        let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()).expect("write"));
        let out = child.wait_with_output().expect("python3 ran");
        writer.join().expect("writer");
        assert!(out.status.success());
        let got: Vec<&str> = std::str::from_utf8(&out.stdout).expect("utf8").lines().collect();
        assert_eq!(got.len(), want.len());
        let differ: Vec<usize> = (0..want.len()).filter(|&i| got[i] != want[i]).collect();
        assert!(differ.is_empty(), "{} of {} grid inputs differ; first at {}: lab {} second {}", differ.len(), want.len(), differ[0], want[differ[0]], got[differ[0]]);
        println!("{} grid inputs (half in target form, half in difficulty form): no difference", want.len());
    }

    // ------------------------------------------------------------ L12: the genesis anchor

    fn l12((rule, anchor_at_first): (Rule, bool)) {
        let broken = l12_broken(rule, anchor_at_first);
        for b in &broken {
            println!("{} {b}", rule.name());
        }
        assert!(broken.is_empty(), "{} (anchor at {}): {} of 8 gap runs break the DR-2 line; first: {}", rule.name(), if anchor_at_first { "block 1" } else { "genesis" }, broken.len(), broken[0]);
    }

    rows! { l12:
        #[ignore = "RED: 8 of 8 gap runs break the DR-2 line; gap 0 s: 602 blocks in the first hour (r0 92)"]
        story_19_2e_l12_anchor_genesis_asert_1h => (Rule::Asert(3_600), false);
        #[ignore = "RED: 8 of 8 gap runs break the DR-2 line; gap 0 s: 1821 blocks in the first hour (r0 92)"]
        story_19_2e_l12_anchor_genesis_asert_4h => (Rule::Asert(14_400), false);
        #[ignore = "RED: 8 of 8 gap runs break the DR-2 line; gap 0 s: 603 blocks in the first hour (r0 92)"]
        story_19_2e_l12_anchor_block_one_asert_1h => (Rule::Asert(3_600), true);
        #[ignore = "RED: 8 of 8 gap runs break the DR-2 line; gap 0 s: 1822 blocks in the first hour (r0 92)"]
        story_19_2e_l12_anchor_block_one_asert_4h => (Rule::Asert(14_400), true);
    }

    // ------------------------------------------------------------ L14: DW-1305

    fn l14(rule: Rule) {
        let rows = l14_rows(rule);
        // three stampers x five shares x five seeds
        assert_eq!(rows.len(), 75);
        let broken: Vec<&Lie> = rows.iter().filter(|r| !l14_passes(r.mean_block_secs)).collect();
        let worst = rows.iter().max_by(|a, b| a.mean_block_secs.total_cmp(&b.mean_block_secs)).expect("rows");
        println!("{}: slowest {worst:?}", rule.name());
        assert!(broken.is_empty(), "{}: {} of {} runs are over {L14_MAX_MEAN_SECS} s; slowest {worst:?}", rule.name(), broken.len(), rows.len());
    }

    rows! { l14:
        #[ignore = "RED: 15 of 75 runs over 61.2 s; slowest 62.64 s (S8, 49 %)"]
        story_19_2e_l14_lying_minority_cap_1010 => Rule::RiseCap(1_010);
        #[ignore = "RED: 15 of 75 runs over 61.2 s; slowest 63.12 s (S8, 49 %)"]
        story_19_2e_l14_lying_minority_cap_1012 => Rule::RiseCap(1_012);
    }
}
