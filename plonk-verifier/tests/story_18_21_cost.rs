//! Story 18.21, criterion 10: cost under attack. `[CANDIDATE]`; nothing clears I-9.
//!
//! The inputs that make the verifier do ALL its work (the codec, the transcript, both multi-exponentiations and the pairing) are those that pass the algebraic
//! relation and then fail, or pass, the pairing. Under the committed (pinned) keys this test builds them by hand: every claimed scalar at full width (r - 1,
//! r - 2, ...) with `claimed[0]` re-solved so the relation holds; every point slot a point of the largest x below p on the curve (the decompression's square
//! root and the MSMs take every point at full width; arkworks' variable-base MSM has no shortcut for a point's value, so the point choice is recorded, not
//! tuned), and the slowest input any leg of criterion 1 found (its record's `slowest`, when a differential record exists for this machine: absent, the output
//! says so). Each is verified 400 times in release; the median and p99 must be under the 10 ms budget of `tests/speed.rs`, and, on the machine of the
//! committed record (`testnet/results/story-18-17/verify-speed-record.json`) at a quiet load, within its factors of the recorded honest figures. The figures are
//! recorded beside the junk charge they are stated against (DW-1019, cited, not reopened).

mod common;
mod story_18_21_support;
use common::*;
use story_18_21_support::*;

use agc_plonk_verifier::{seam, verify, Error, Proof};
use ark_bn254::{Fq, Fr};
use ark_ff::Field;
use std::time::Instant;

const RECORD: &str = include_str!("../../testnet/results/story-18-17/verify-speed-record.json");
const RUNS: usize = 400;

fn num_after(s: &str, key: &str) -> Option<f64> {
    let at = s.find(&format!("\"{key}\""))? + key.len() + 2;
    let t = s[at..].trim_start().strip_prefix(':')?.trim_start();
    let end = t.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).unwrap_or(t.len());
    t[..end].parse().ok()
}

/// (median_ms, p99_ms) of `shape` ("one_input" / "two_input") in `machine`'s record. `None` when the record has no entry for the machine (no verdict
/// against it); a PANIC when the machine's entry exists and lacks the shape, so another machine's figures can never be read in its place: the entry is
/// bounded by the next `"machine"` key (and by its own `"markdown"`, which ends an entry).
fn reference(machine: &str, shape: &str) -> Option<(f64, f64)> {
    let at = RECORD.find(&format!("\"machine\": \"{machine}\""))?;
    let rest = &RECORD[at + 1..];
    let end = [rest.find("\"machine\""), rest.find("\"markdown\"")].into_iter().flatten().min().unwrap_or(rest.len());
    let rec = &rest[..end];
    let sh = &rec[rec.find(&format!("\"{shape}\"")).unwrap_or_else(|| panic!("the speed record's entry for {machine} has no {shape}: fix the record (R2)"))..];
    let fig = |k: &str| num_after(sh, k).unwrap_or_else(|| panic!("the speed record's {machine} {shape} has no {k}"));
    Some((fig("median_ms"), fig("p99_ms")))
}

fn load1() -> f64 {
    std::fs::read_to_string("/proc/loadavg").ok().and_then(|t| t.split(' ').next().and_then(|x| x.parse().ok())).unwrap_or(0.0)
}

/// The points of the largest x < p that lie on the curve, `n` of them, in compressed form (flag 11).
fn largest_x_points(n: usize) -> Vec<[u8; 32]> {
    let mut out = vec![];
    let mut x = -Fq::from(1u64);
    while out.len() < n {
        if (x.square() * x + Fq::from(3u64)).sqrt().is_some() {
            let mut b = fq_be(&x);
            b[0] |= 0xc0;
            out.push(b);
        }
        x -= Fq::from(1u64);
    }
    out
}

/// The maximal-work forms of an honest proof under its own key: full-width scalars (relation re-solved), largest-x points (relation re-solved).
fn worst_cases(m: &Material, vk: &agc_plonk_verifier::VerifyingKey) -> Vec<(String, Vec<u8>)> {
    let mut out = vec![];
    let mut p = Proof::from_bytes(&m.proof).expect("an honest proof");
    for (i, c) in p.claimed.iter_mut().enumerate().skip(1) {
        *c = -Fr::from(i as u64); // r - i: full width
    }
    p.shifted_claimed = -Fr::from(7u64);
    p.claimed[0] = seam::derive(vk, &p, &m.inputs).expect("derive").const_lin;
    out.push((format!("{}: every scalar full width, the relation re-solved", m.shape.name()), p.to_bytes().to_vec()));
    let mut b = m.proof.clone();
    for (pt, off) in largest_x_points(9).iter().zip(agc_plonk_verifier::POINT_OFFSETS) {
        b[off..off + 32].copy_from_slice(pt);
    }
    let mut q = Proof::from_bytes(&b).expect("largest-x points are legal");
    for (i, c) in q.claimed.iter_mut().enumerate().skip(1) {
        *c = -Fr::from(i as u64 + 100);
    }
    q.claimed[0] = seam::derive(vk, &q, &m.inputs).expect("derive").const_lin;
    out.push((format!("{}: every point of the largest x, every scalar full width, the relation re-solved", m.shape.name()), q.to_bytes().to_vec()));
    out.push((format!("{}: the honest proof", m.shape.name()), m.proof.clone()));
    out
}

/// The slowest input of this machine's latest differential record, if there is one: (key, proof, inputs).
fn slowest_from_differential() -> Option<(Sh, Vec<u8>, Vec<[u8; 32]>, String)> {
    let dir = record_dir();
    let mut found: Vec<_> = std::fs::read_dir(&dir).ok()?.flatten().map(|e| e.path()).filter(|p| {
        p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(&format!("differential-{}-", machine())) && n.ends_with(".json"))
    }).collect();
    found.sort();
    let path = found.pop()?;
    let text = std::fs::read_to_string(&path).ok()?;
    let s = &text[text.find("\"slowest\"")?..];
    let field = |k: &str| -> Option<String> {
        let at = s.find(&format!("\"{k}\": \""))? + k.len() + 5;
        Some(s[at..at + s[at..].find('"')?].to_string())
    };
    let key = match field("key")?.as_str() {
        "one" => Sh::One,
        "two" => Sh::Two,
        other => panic!("{}: the slowest input's key is {other:?}, neither \"one\" nor \"two\": a broken record (R2)", path.display()),
    };
    Some((key, hex_decode(&field("proof")?), words(&field("inputs")?), path.display().to_string()))
}

#[test]
fn story_18_21_the_worst_case_inputs_verify_within_the_budget() {
    let (one, two) = committed_keys();
    let honest = committed_honest();
    let mut cases: Vec<(Sh, String, Vec<u8>, Vec<[u8; 32]>)> = vec![];
    for sh in [Sh::One, Sh::Two] {
        let m = honest.iter().find(|m| m.shape == sh).expect("an honest proof of each shape");
        let vk = if sh == Sh::One { &one } else { &two };
        for (what, proof) in worst_cases(m, vk) {
            cases.push((sh, what, proof, m.inputs.clone()));
        }
    }
    // the constructed worst cases (not the differential's slowest input, which may be refused anywhere) must reach the pairing: a case refused
    // by an earlier, cheaper check would time that check, not the worst case, and the budget would hold for the wrong reason
    let constructed = cases.len();
    match slowest_from_differential() {
        Some((sh, proof, inputs, path)) => cases.push((sh, format!("{}: the slowest input of {path}", sh.name()), proof, inputs)),
        None => println!("NOTICE: no differential record of machine {} under {}: the slowest-input leg waits for story_18_21_generated's record (AGC_WRITE_RECORDS=1)", machine(), record_dir().display()),
    }
    let load_before = load1();
    let limit = num_after(RECORD, "quiet_load_limit").expect("quiet_load_limit");
    let (mf, pf) = (num_after(RECORD, "median_factor").expect("median_factor"), num_after(RECORD, "p99_factor").expect("p99_factor"));
    let mut rows = vec![];
    for (n, (sh, what, proof, inputs)) in cases.iter().enumerate() {
        let vk = if *sh == Sh::One { &one } else { &two };
        let verdict = verify(vk, proof, inputs);
        if n < constructed {
            assert!(
                matches!(verdict, Ok(()) | Err(Error::OpeningCheck)),
                "{what}: refused before the pairing ({verdict:?}), so this case does not time the worst case"
            );
        }
        let mut t = Vec::with_capacity(RUNS);
        for _ in 0..RUNS {
            let s = Instant::now();
            let r = verify(vk, proof, inputs);
            t.push(s.elapsed().as_secs_f64() * 1e3);
            assert_eq!(r, verdict, "{what}: the verdict is not stable");
        }
        t.sort_by(|a, b| a.total_cmp(b));
        let (median, p99) = (t[RUNS / 2], t[RUNS * 99 / 100]);
        println!("{what}: {verdict:?}; median {median:.2} ms, p99 {p99:.2} ms");
        assert!(median < 10.0 && p99 < 10.0, "{what}: over the 10 ms budget of tests/speed.rs: median {median:.2} ms, p99 {p99:.2} ms");
        let shape = if *sh == Sh::One { "one_input" } else { "two_input" };
        let quiet = load1() <= limit;
        if let (Some((rm, rp)), true) = (reference(&machine(), shape), quiet) {
            assert!(median <= mf * rm, "{what}: median {median:.2} ms is over {mf} x the recorded honest median {rm} ms of {}", machine());
            assert!(p99 <= pf * rp, "{what}: p99 {p99:.2} ms is over {pf} x the recorded honest p99 {rp} ms of {}", machine());
        } else {
            println!("{what}: no verdict against the record (machine {}, load {:.2}, quiet limit {limit})", machine(), load1());
        }
        rows.push(format!(
            "{{\"case\": {}, \"verdict\": {}, \"median_ms\": {median:.3}, \"p99_ms\": {p99:.3}}}",
            js(what),
            js(&format!("{verdict:?}"))
        ));
    }
    let charge = |k: &str| num_after(RECORD, k).map(|v| v.to_string()).unwrap_or_else(|| "null".into());
    let body = format!(
        "{{\n  \"story\": \"18.21\",\n  \"test\": \"story_18_21_the_worst_case_inputs_verify_within_the_budget\",\n  \"machine\": {},\n  \"commit\": {},\n  \"date\": {},\n  \"runs_each\": {RUNS},\n  \"load_before\": {load_before:.2},\n  \"load_after\": {:.2},\n  \"budget_ms\": 10,\n  \"junk_charge_dw_1019\": {{\"one_input_charge_us\": {}, \"two_input_charge_us\": {}}},\n  \"cases\": [\n    {}\n  ]\n}}\n",
        js(&machine()),
        js(&commit()),
        js(&today()),
        load1(),
        charge("one_input_charge_us"),
        charge("two_input_charge_us"),
        rows.join(",\n    ")
    );
    write_record(&format!("cost-{}-{}.json", machine(), today()), &body);
}
