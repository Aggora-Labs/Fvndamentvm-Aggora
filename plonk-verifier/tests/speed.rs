//! The budget: a verify takes under 10 ms (Story 14.5), and (Story 18.17, EA-12, DW-802) it stays within a stated factor of the COMMITTED RECORD of the machine
//! it runs on (`testnet/results/story-18-17/verify-speed-record.json`: one entry per named machine at a named load; its `format_doc` says how the figures and
//! the factors are chosen). On a machine with no record only the 10 ms budget is enforced, and the output says so. A run whose load average is above the
//! record's `quiet_load_limit` prints `NOT QUIET` and claims no verdict against the record. The machine is `AGC_SPEED_MACHINE`, else the hostname.

mod common;
use common::*;

use agc_plonk_verifier::verify;
use std::time::Instant;

const RECORD: &str = include_str!("../../testnet/results/story-18-17/verify-speed-record.json");

/// The first number after `"key":` in `s`.
fn num_after(s: &str, key: &str) -> Option<f64> {
    let at = s.find(&format!("\"{key}\""))? + key.len() + 2;
    let t = s[at..].trim_start().strip_prefix(':')?.trim_start();
    let end = t.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).unwrap_or(t.len());
    t[..end].parse().ok()
}

/// The (median_ms, p99_ms) of `shape` in `machine`'s record, if the record has one.
fn reference(json: &str, machine: &str, shape: &str) -> Option<(f64, f64)> {
    let at = json.find(&format!("\"machine\": \"{machine}\""))?;
    let rec = &json[at..];
    let rec = &rec[..rec.find("\"markdown\"").unwrap_or(rec.len())];
    let sh = &rec[rec.find(&format!("\"{shape}\""))?..];
    Some((num_after(sh, "median_ms")?, num_after(sh, "p99_ms")?))
}

fn machine() -> String {
    std::env::var("AGC_SPEED_MACHINE")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| std::fs::read_to_string("/proc/sys/kernel/hostname").ok())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .unwrap_or_default()
        .trim()
        .to_string()
}
fn cpu() -> String {
    let t = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    t.lines().find(|l| l.starts_with("model name")).and_then(|l| l.split(':').nth(1)).unwrap_or("unknown").trim().to_string()
}
fn load1() -> f64 {
    std::fs::read_to_string("/proc/loadavg").ok().and_then(|t| t.split(' ').next().and_then(|x| x.parse().ok())).unwrap_or(0.0)
}

/// What a run says: `Err` is a failure message. Pure, so the planted cases (V2 to V4) need no real load.
fn judge(shape: &str, median: f64, p99: f64, load: f64, rec: Option<(f64, f64)>, mf: f64, pf: f64, limit: f64) -> Result<String, String> {
    if !(median < 10.0 && p99 < 10.0) {
        return Err(format!("{shape}: over the 10 ms budget: median {median:.2} ms, p99 {p99:.2} ms"));
    }
    let Some((rm, rp)) = rec else { return Ok(format!("{shape}: no record for this machine; only the 10 ms budget was enforced")) };
    if load > limit {
        return Ok(format!("{shape}: NOT QUIET (load {load:.2} > {limit}): no verdict against the record (median {median:.2} ms vs {rm:.2}, p99 {p99:.2} ms vs {rp:.2})"));
    }
    if median > mf * rm {
        return Err(format!("{shape}: median {median:.2} ms is {:.2}x the record {rm:.2} ms (limit {mf}x)", median / rm));
    }
    if p99 > pf * rp {
        return Err(format!("{shape}: p99 {p99:.2} ms is {:.2}x the record {rp:.2} ms (limit {pf}x)", p99 / rp));
    }
    Ok(format!("{shape}: within the record (median {median:.2} vs {rm:.2} ms, p99 {p99:.2} vs {rp:.2} ms)"))
}

/// `check`'s glue as a pure function of the machine, the load and the committed record, so a test can drive it with a planted slow run.
fn check_with(shape: &str, median: f64, p99: f64, machine: &str, load: f64, json: &str) -> Result<String, String> {
    let key = |k: &str| num_after(json, k).unwrap_or_else(|| panic!("the speed record lacks {k}"));
    judge(shape, median, p99, load, reference(json, machine, shape), key("median_factor"), key("p99_factor"), key("quiet_load_limit"))
}

fn check(shape: &str, times: &mut Vec<f64>) {
    assert!(times.len() >= 100, "too few runs for a p99");
    times.sort_by(|a, b| a.total_cmp(b));
    let median = times[times.len() / 2];
    let p99 = times[times.len() * 99 / 100];
    let (m, load) = (machine(), load1());
    println!("{shape} verify, release, {} runs: min {:.2} ms, median {:.2} ms, p99 {:.2} ms, max {:.2} ms", times.len(), times[0], median, p99, times[times.len() - 1]);
    println!("machine {m:?}, CPU {}, load average {load:.2}", cpu());
    match check_with(shape, median, p99, &m, load, RECORD) {
        Ok(s) => println!("{s}"),
        Err(e) => panic!("{e}"),
    }
}

#[test]
fn the_speed_judge_covers_the_planted_cases() {
    let rec = Some((1.88, 2.19));
    // V1: quiet and on the record
    assert!(judge("one_input", 1.9, 2.2, 0.5, rec, 2.0, 2.5, 1.5).unwrap().contains("within the record"));
    // V2: the 7 ms busy case at a low load fails, naming the factor (and so does a slow p99 alone)
    let e = judge("one_input", 7.0, 8.0, 0.5, rec, 2.0, 2.5, 1.5).unwrap_err();
    assert!(e.contains("3.72x"), "{e}");
    assert!(judge("one_input", 1.9, 6.0, 0.5, rec, 2.0, 2.5, 1.5).unwrap_err().contains("p99"));
    // V3: a loaded run is NOT QUIET, no verdict against the record
    assert!(judge("one_input", 7.0, 8.0, 4.0, rec, 2.0, 2.5, 1.5).unwrap().contains("NOT QUIET"));
    // V4: no record: only the 10 ms budget
    assert!(judge("one_input", 7.0, 8.0, 0.5, None, 2.0, 2.5, 1.5).unwrap().contains("no record"));
    assert!(judge("one_input", 11.0, 12.0, 0.5, None, 2.0, 2.5, 1.5).is_err());
    // the glue from the committed record to the judge: right keys, right order (a planted 7 ms run on `server` at a low load fails; at a high load it is NOT QUIET)
    assert!(check_with("one_input", 7.0, 8.0, "server", 0.5, RECORD).unwrap_err().contains("3.72x"));
    assert!(check_with("two_input", 1.9, 6.0, "server", 0.5, RECORD).unwrap_err().contains("p99"));
    assert!(check_with("one_input", 1.9, 2.2, "server", 0.5, RECORD).unwrap().contains("within the record"));
    assert!(check_with("one_input", 7.0, 8.0, "server", 4.0, RECORD).unwrap().contains("NOT QUIET"));
    assert!(check_with("one_input", 7.0, 8.0, "elsewhere", 0.5, RECORD).unwrap().contains("no record"));
    // the record parses, and the three quiet runs (1.87 to 1.96 ms) sit inside the factor
    let (m, p) = reference(RECORD, "server", "two_input").unwrap();
    assert_eq!((m, p), (1.90, 2.25));
    assert!(1.96 <= 2.0 * reference(RECORD, "server", "one_input").unwrap().0);
    assert!(reference(RECORD, "no-such-machine", "one_input").is_none());
}

/// DW-802 (Story 18.17): the junk charge is STATED as a multiple of the recorded verify time, in the record and in `docs/fees.md` section 9, and the
/// statement is held to the constants in `junk_defence.rs`, so it cannot drift. No constant is changed by this story.
#[test]
fn the_junk_charge_is_stated_as_a_multiple_of_the_recorded_verify_time() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../node/base_layer/core/src/agc_service/junk_defence.rs")).unwrap();
    let konst = |name: &str| -> f64 {
        let l = src.lines().find(|l| l.starts_with(&format!("pub const {name}:"))).unwrap_or_else(|| panic!("{name}"));
        l.split('=').nth(1).unwrap().trim().trim_end_matches(';').replace('_', "").parse().unwrap()
    };
    let (one, two) = (konst("VERIFY_COST_US"), konst("VERIFY_COST_TWO_INPUT_US"));
    let junk = &RECORD[RECORD.find("\"junk_charge\"").unwrap()..];
    assert_eq!(num_after(junk, "one_input_charge_us"), Some(one), "the stated charge differs from VERIFY_COST_US");
    assert_eq!(num_after(junk, "two_input_charge_us"), Some(two), "the stated charge differs from VERIFY_COST_TWO_INPUT_US");
    let (om, op) = reference(RECORD, "server", "one_input").unwrap();
    let (tm, tp) = reference(RECORD, "server", "two_input").unwrap();
    let r1 = |x: f64| (x * 10.0).round() / 10.0;
    for (key, want) in [
        ("one_input_charge_over_median", r1(one / 1000.0 / om)),
        ("one_input_charge_over_p99", r1(one / 1000.0 / op)),
        ("two_input_charge_over_median", r1(two / 1000.0 / tm)),
        ("two_input_charge_over_p99", r1(two / 1000.0 / tp)),
    ] {
        assert_eq!(num_after(junk, key), Some(want), "{key}");
    }
    // the ceiling day: 2^25 B over 778 B payments in a 60 s block
    let per_sec: f64 = 33_554_432.0 / 778.0 / 60.0;
    assert_eq!(num_after(junk, "ceiling_payments_per_sec"), Some((per_sec * 10.0).round() / 10.0));
    assert_eq!(num_after(junk, "ceiling_day_cores_at_recorded_median"), Some((per_sec * om / 1000.0 * 100.0).round() / 100.0));
    assert_eq!(num_after(junk, "ceiling_day_four_core_limit_ms"), Some((4.0 / per_sec * 1000.0 * 100.0).round() / 100.0));
    // the stated charge never understates the cost on the recorded machine (the stop rule)
    assert!(one / 1000.0 > op && two / 1000.0 > tp);
    // docs/fees.md section 9 carries the sentence with the same figures
    let fees = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../docs/fees.md")).unwrap();
    let sec = &fees[fees.find("DW-802, Story 18.17").expect("fees.md section 9 states the junk charge as a multiple")..];
    for t in ["3.4 times", "2.9 times", "3.8 times", "3.2 times", "1.35 cores", "5.56 ms"] {
        assert!(sec[..sec.find("\n\n").unwrap_or(sec.len())].contains(t), "docs/fees.md section 9 lacks {t}");
    }
}

#[test]
fn a_verify_takes_under_10_ms_median_and_p99() {
    let c = load_corpus();
    let vk = main_vk(&c);
    let h = &c.honest[0];
    verify(&vk, &h.proof, &h.inputs).unwrap(); // warm up
    let mut times: Vec<f64> = (0..400)
        .map(|_| {
            let t = Instant::now();
            verify(&vk, &h.proof, &h.inputs).unwrap();
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    check("one_input", &mut times);
}

/// Story 14.8a: the TWO-input shape's verify cost on this machine (the node's per-list junk charge is stated against its p99:
/// `MEASURED_VERIFY_TWO_INPUT_P99_US`, `VERIFY_COST_TWO_INPUT_US` in `node/.../agc_service/junk_defence.rs`). The oracle's honest two-input proof
/// under the committed two-input key (`corpus2/`), 400 runs. Fails if the 10 ms budget is missed.
#[test]
fn a_two_input_verify_takes_under_10_ms_median_and_p99() {
    use agc_plonk_verifier::{Shape, VerifyingKey};
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("corpus2");
    let vk = VerifyingKey::from_bytes_for(Shape::TwoInput, &std::fs::read(dir.join("vk2.bin")).unwrap()).unwrap();
    let text = std::fs::read_to_string(dir.join("corpus2.txt")).unwrap();
    let line = text.lines().find(|l| l.starts_with("honest valid ")).expect("the honest valid case");
    let f: Vec<&str> = line.split(' ').collect();
    let proof = hex_decode(f[2]);
    let inputs: Vec<[u8; 32]> = f[3].split(',').map(|w| hex_decode(w).try_into().unwrap()).collect();
    assert_eq!(inputs.len(), 13);
    verify(&vk, &proof, &inputs).unwrap();
    let mut times: Vec<f64> = (0..400)
        .map(|_| {
            let t = Instant::now();
            verify(&vk, &proof, &inputs).unwrap();
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    check("two_input", &mut times);
}
