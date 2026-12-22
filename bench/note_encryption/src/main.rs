//! Story 1.6's measurements: what one output costs on the wire, and what scanning costs a wallet.
//! `cargo run --release --locked` (README). `--quick` shrinks the block for a smoke run.
//!
//! Everything printed as `[MEASURED]` here ran on this machine, in this process, on the code in `src/lib.rs`.

use ark_ec::CurveGroup;
use ark_grumpkin::Projective;
use note_encryption::block::*;
use note_encryption::*;
use std::hint::black_box;
use std::time::Instant;
use zcash_note_encryption::{try_note_decryption, Domain, EphemeralKeyBytes};

const EPOCH: u32 = 11;

/// The median: the middle value, or **the mean of the two middle values for an even count**. NaN for no values.
/// (An earlier version returned the upper middle element for an even count, which biased the recorded "median of 4 paired
/// reps" of 2026-09-27; `results/2026-09-27.txt` was printed by that version. README §3 says what the true figure is.)
fn median(v: &[f64]) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).expect("no NaN in a timing"));
    let n = s.len();
    if n % 2 == 1 {
        s[n / 2]
    } else {
        (s[n / 2 - 1] + s[n / 2]) / 2.0
    }
}

const VALUE_FLAGS: [&str; 4] = ["--outputs", "--scan-reps", "--build-threads", "--settle"];
const BOOL_FLAGS: [&str; 2] = ["--quick", "--trace"];

fn usage_error(msg: &str) -> ! {
    eprintln!("note_encryption: {msg}");
    eprintln!("usage: note_encryption [--quick] [--trace] [--outputs N>=1] [--scan-reps N>=1] [--build-threads N>=1] [--settle SECONDS]");
    std::process::exit(2)
}

/// A flag's whole-number value, or `default` when the flag is absent. **A flag that is present but has no value or an
/// unparsable one is an error, never a silent default**; so are an unknown flag and a flag given twice (which of two
/// values was meant is not guessed). `main` turns an `Err` into exit status 2.
fn parse_args(args: &[String], defaults: &[(&str, usize)]) -> Result<Vec<(String, usize)>, String> {
    let mut seen: Vec<&str> = Vec::new();
    let mut i = 1;
    while i < args.len() {
        let a = args[i].as_str();
        if VALUE_FLAGS.contains(&a) || BOOL_FLAGS.contains(&a) {
            if seen.contains(&a) {
                return Err(format!("{a} is given more than once"));
            }
            seen.push(a);
            i += if VALUE_FLAGS.contains(&a) { 2 } else { 1 };
        } else {
            return Err(format!("unknown argument {a:?}"));
        }
    }
    defaults
        .iter()
        .map(|(name, default)| {
            let v = match args.iter().position(|a| a == name) {
                None => *default,
                Some(i) => match args.get(i + 1).map(|v| v.parse::<usize>()) {
                    Some(Ok(v)) => v,
                    Some(Err(_)) => return Err(format!("{name} needs a whole number, got {:?}", args[i + 1])),
                    None => return Err(format!("{name} needs a value")),
                },
            };
            Ok((name.to_string(), v))
        })
        .collect()
}

/// The `--outputs`, `--scan-reps` and `--build-threads` counts must be at least 1 (a zero block or zero reps measures nothing).
fn check_counts(parsed: &[(String, usize)]) -> Result<(), String> {
    for (name, v) in parsed {
        if ["--outputs", "--scan-reps", "--build-threads"].contains(&name.as_str()) && *v < 1 {
            return Err(format!("{name} must be at least 1"));
        }
    }
    Ok(())
}

/// Time `f` over `iters` calls, `rounds` times; returns (median, min) in microseconds per call.
fn time_us<F: FnMut(usize)>(rounds: usize, iters: usize, mut f: F) -> (f64, f64) {
    f(0); // warm up
    let mut per = Vec::new();
    for _ in 0..rounds {
        let t = Instant::now();
        for i in 0..iters {
            f(i);
        }
        per.push(t.elapsed().as_secs_f64() * 1e6 / iters as f64);
    }
    let min = per.iter().cloned().fold(f64::MAX, f64::min);
    (median(&per), min)
}

fn load() -> String {
    std::fs::read_to_string("/proc/loadavg").map(|s| s.split_whitespace().take(3).collect::<Vec<_>>().join(" ")).unwrap_or_default()
}

fn temp_c() -> String {
    std::fs::read_to_string("/sys/class/thermal/thermal_zone0/temp")
        .ok()
        .and_then(|t| t.trim().parse::<f64>().ok())
        .map(|m| format!("{:.0} C", m / 1000.0))
        .unwrap_or_else(|| "n/a".into())
}

fn cpu() -> String {
    std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|s| s.lines().find(|l| l.starts_with("model name")).map(|l| l.split(':').nth(1).unwrap_or("").trim().to_string()))
        .unwrap_or_default()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let quick = args.iter().any(|a| a == "--quick");
    let parsed = parse_args(
        &args,
        &[
            ("--outputs", if quick { 2_000 } else { 92_592 }),
            ("--scan-reps", if quick { 1 } else { 5 }),
            // Building the block is not timed, but eight busy threads heat a laptop and the timed scan that follows then
            // runs slower (measured: ~130 us an output cool, ~190 us right after an 8-thread build). So build on two, and settle.
            ("--build-threads", 2),
            ("--settle", if quick { 0 } else { 20 }),
        ],
    )
    .and_then(|p| check_counts(&p).map(|()| p))
    .unwrap_or_else(|e| usage_error(&e));
    let arg = |name: &str| parsed.iter().find(|(n, _)| n == name).map(|(_, v)| *v).expect("declared above");
    let (big, scan_reps, build_threads, settle_s) = (arg("--outputs"), arg("--scan-reps"), arg("--build-threads"), arg("--settle"));
    let (rounds, iters) = if quick { (3, 200) } else { (7, 1_000) };
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);

    println!("machine: {} · {} threads · built with {} · load average at start: {}", cpu(), threads, env!("NE_RUSTC_VERSION"), load());
    let asm = if cfg!(feature = "asm") { "ark-ff asm ON" } else { "ark-ff asm off" };
    let adx = if cfg!(all(target_arch = "x86_64", target_feature = "bmi2", target_feature = "adx")) { "bmi2+adx enabled" } else { "bmi2+adx not enabled" };
    println!(
        "pins: zcash_note_encryption 0.5.0 · ark-grumpkin 0.5.0 ({asm}; {adx}; variable-time scalar mul) · chacha20poly1305 0.10.1 · blake2b_simd 1.0.5\n"
    );

    // ---------------------------------------------------------------------------------------------
    // 1. Bytes per output, from a real encrypted output.
    // ---------------------------------------------------------------------------------------------
    let alice = wallet("alice", 0);
    let note = Note { to: alice.address(), value: 123_456_789, rseed: [9; 32], epoch: EPOCH };
    let out = encrypt(&note);
    let wire = out.to_bytes();
    assert_eq!(wire.len(), OUTPUT_LEN);
    println!("== 1. Bytes per output  [MEASURED: len() of the serialised record]");
    println!("  note commitment          {:>4} B   (already in the transaction before this story)", COMMITMENT_LEN);
    println!("  ephemeral key (epk)      {:>4} B   one compressed Grumpkin point", out.epk.len());
    println!("  tag field                {:>4} B   byte 0 the view tag, 31 reserved   [D-17]", out.tag_field.len());
    println!("  note ciphertext          {:>4} B   {} B plaintext (value 8 + rseed 32) + 16 B Poly1305", out.ct.0.len(), PLAINTEXT_LEN);
    println!("  --------------------------------");
    println!("  note encryption, added   {:>4} B   epk + tag field + ciphertext", ENCRYPTION_LEN);
    println!("  whole output record      {:>4} B\n", wire.len());

    // ---------------------------------------------------------------------------------------------
    // 2. Per-stage cost of one scanned output.
    // ---------------------------------------------------------------------------------------------
    let others = other_addresses(16);
    let pool = make_block(512, EPOCH, &alice.address(), &[], &others, threads);
    let outs: Vec<Output> = pool.iter().map(|b| Output::from_bytes(b).unwrap()).collect();
    let epk_bytes: Vec<EphemeralKeyBytes> = outs.iter().map(|o| EphemeralKeyBytes(o.epk)).collect();
    let epks: Vec<Point> = epk_bytes.iter().map(|b| AgcDomain::epk(b).unwrap()).collect();
    let secrets: Vec<[u8; 32]> = epks.iter().map(|e| AgcDomain::ka_agree_dec(&alice, e)).collect();
    let domain = AgcDomain { epoch: EPOCH };
    let n = outs.len();

    println!("== 2. One output, stage by stage  [MEASURED, microseconds per output: median of {rounds} rounds x {iters} calls (min in brackets)]");
    let (d_med, d_min) = time_us(rounds, iters, |i| {
        black_box(AgcDomain::epk(black_box(&epk_bytes[i % n])));
    });
    let (m_med, m_min) = time_us(rounds, iters, |i| {
        let _ = black_box(*black_box(epks[i % n]).get() * black_box(alice.scalar()));
    });
    let projs: Vec<Projective> = epks.iter().map(|e| *e.get() * alice.scalar()).collect();
    let (n_med, n_min) = time_us(rounds, iters, |i| {
        let _ = black_box(black_box(projs[i % n]).into_affine());
    });
    let (e_med, e_min) = time_us(rounds, iters, |i| {
        black_box(AgcDomain::ka_agree_dec(black_box(&alice), black_box(&epks[i % n])));
    });
    let (t_med, t_min) = time_us(rounds, iters * 20, |i| {
        black_box(view_tag(black_box(&secrets[i % n])));
    });
    let (k_med, k_min) = time_us(rounds, iters * 20, |i| {
        black_box(AgcDomain::kdf(black_box(secrets[i % n]), black_box(&epk_bytes[i % n])));
    });
    // A matching output, the whole crate path: epk decode + ECDH + KDF + AEAD + parse + commitment + epk re-derivation.
    let matching: Vec<Output> = (0..64u64)
        .map(|i| encrypt(&Note { to: alice.address(), value: i, rseed: seed_bytes("match", i), epoch: EPOCH }))
        .collect();
    let (c_med, c_min) = time_us(rounds, 200, |i| {
        black_box(try_note_decryption(&domain, &alice, black_box(&matching[i % 64])).is_some());
    });
    println!("  decode epk (one sqrt in Fq)                     {:>8.1}  ({:.1})", d_med, d_min);
    println!("  ECDH, scalar multiplication only (projective)   {:>8.1}  ({:.1})", m_med, m_min);
    println!("  ECDH, normalise to affine (one inversion)       {:>8.1}  ({:.1})", n_med, n_min);
    println!("  ECDH as the scanner calls it (ka_agree_dec)     {:>8.1}  ({:.1})", e_med, e_min);
    println!("  view tag (one BLAKE2b, one byte kept)           {:>8.2}  ({:.2})", t_med, t_min);
    println!("  KDF (BLAKE2b, 64 B in)                          {:>8.2}  ({:.2})", k_med, k_min);
    println!("  a MATCHING output, whole try_note_decryption    {:>8.1}  ({:.1})", c_med, c_min);
    println!("    (adds the AEAD, the commitment check and esk.G to re-derive epk: a second scalar multiplication)");

    let scanner_per_output = d_med + e_med + t_med;
    println!("  => an output that is not ours, tag path: {:.1} us  = decode + ECDH + tag", scanner_per_output);
    println!("     of which the ECDH is {:.1}%\n", 100.0 * e_med / scanner_per_output);

    // Control: the same ECDH step on Curve25519.
    let x_sk: Vec<[u8; 32]> = (0..n as u64).map(|i| seed_bytes("x25519-sk", i)).collect();
    let x_pk: Vec<[u8; 32]> = x_sk.iter().map(control::basepoint_mul).collect();
    let (x_med, x_min) = time_us(rounds, iters, |i| {
        black_box(control::ecdh(black_box(&x_pk[i % n]), black_box(&x_sk[(i + 1) % n])));
    });
    println!("  control, NOT AGC: X25519 ECDH (curve25519-dalek, constant-time ladder, no decode step): {:.1} us ({:.1})", x_med, x_min);
    println!("  control against Grumpkin's decode + ECDH: {:.2}x\n", scanner_per_output / x_med);

    // ---------------------------------------------------------------------------------------------
    // 3. Scanning a whole block.
    // ---------------------------------------------------------------------------------------------
    println!("== 3. Scanning one block  [MEASURED, one thread, one wallet key]");
    let mine = [big / 7, big / 3, big / 2, big - 1, 0, big / 5, big / 4, big / 9];
    let mut mine_sorted = mine.to_vec();
    mine_sorted.sort();
    mine_sorted.dedup();
    let t = Instant::now();
    let block = make_block(big, EPOCH, &alice.address(), &mine_sorted, &others, build_threads);
    println!("  built a block of {} outputs ({:.1} MB) in {:.1} s on {} threads (not part of any timing below)", big, (big * OUTPUT_LEN) as f64 / 1e6, t.elapsed().as_secs_f64(), build_threads);
    std::thread::sleep(std::time::Duration::from_secs(settle_s as u64));
    println!("  settled {} s; machine {} at scan start, load {}", settle_s, temp_c(), load());
    // The two modes are interleaved rep by rep (tag, all, tag, all, ...) so both see roughly the same machine state; a
    // laptop that is also running other things drifts by tens of percent over 15 seconds, and back-to-back
    // blocks of runs would attribute that drift to one mode. ⚠️ KNOWN LIMITATION: within a pair the view-tag scan always
    // runs FIRST. A machine that is fast for the first ~10 s and then settles slower (this one) flatters whichever runs
    // first: rep 0 of the recorded run shows the tag path 24.5% "faster", which is that, not the tag. Read reps 1 onward.
    let trace = args.iter().any(|a| a == "--trace");
    let modes = [ScanMode::ViewTag, ScanMode::TrialDecryptAll];
    let mut secs: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
    let mut stats = [ScanStats::default(), ScanStats::default()];
    for rep in 0..scan_reps {
        for (m, mode) in modes.iter().enumerate() {
            let t = Instant::now();
            let r = scan_block(&domain, &alice, &block, *mode);
            secs[m].push(t.elapsed().as_secs_f64());
            assert_eq!(r.found.iter().map(|(i, _)| *i).collect::<Vec<_>>(), mine_sorted, "the scan must find exactly our notes");
            stats[m] = r.stats;
        }
        if trace {
            println!("  rep {rep}: tag {:.1} us/output · all {:.1} us/output", secs[0][rep] * 1e6 / big as f64, secs[1][rep] * 1e6 / big as f64);
        }
    }
    let mut mins = [0.0f64; 2];
    for (m, mode) in modes.iter().enumerate() {
        let med = median(&secs[m]);
        mins[m] = secs[m].iter().cloned().fold(f64::MAX, f64::min);
        println!(
            "  {:<16} best {:>7.3} s per block ({:>6.1} us per output) · median {:.3} s ({:.1} us) · {} reps · found {} of {} · reached the AEAD {} times",
            format!("{mode:?}"),
            mins[m],
            mins[m] * 1e6 / big as f64,
            med,
            med * 1e6 / big as f64,
            scan_reps,
            stats[m].found,
            mine_sorted.len(),
            stats[m].decrypted_attempts
        );
    }
    let ratios: Vec<f64> = (0..scan_reps).map(|i| secs[0][i] / secs[1][i]).collect();
    let saved = 100.0 * (1.0 - median(&ratios));
    println!("  the view tag saved {saved:.1}% of a scan (median of {scan_reps} paired reps: tag time / full-trial time); machine {} at the end\n", temp_c());
    let (tag_s, all_s) = (mins[0], mins[1]);

    // ---------------------------------------------------------------------------------------------
    // 4. The headline numbers, for throughput.py.
    // ---------------------------------------------------------------------------------------------
    let per_out_tag = tag_s * 1e6 / big as f64;
    let per_out_all = all_s * 1e6 / big as f64;
    println!("== 4. Carry to bench/note_encryption/throughput.py   (scan figures are the best of {scan_reps} reps: the least-contended run)");
    println!("RESULT bytes_per_output_added={} bytes_per_output_record={}", ENCRYPTION_LEN, OUTPUT_LEN);
    println!("RESULT scan_us_per_output_view_tag={:.1} scan_us_per_output_trial_all={:.1} x25519_control_us={:.1}", per_out_tag, per_out_all, x_med);
    println!("load average at end: {}", load());
}

#[cfg(test)]
mod tests {
    use super::{check_counts, median, parse_args};

    const DEFAULTS: [(&str, usize); 4] = [("--outputs", 92_592), ("--scan-reps", 5), ("--build-threads", 2), ("--settle", 20)];

    fn parse(args: &[&str]) -> Result<Vec<(String, usize)>, String> {
        let v: Vec<String> = std::iter::once("note_encryption").chain(args.iter().copied()).map(String::from).collect();
        parse_args(&v, &DEFAULTS).and_then(|p| check_counts(&p).map(|()| p))
    }

    fn value(p: &[(String, usize)], name: &str) -> usize {
        p.iter().find(|(n, _)| n == name).unwrap().1
    }

    #[test]
    fn parse_args_takes_defaults_values_and_boolean_flags() {
        let p = parse(&[]).unwrap();
        assert_eq!(value(&p, "--outputs"), 92_592);
        let p = parse(&["--quick", "--outputs", "7", "--trace", "--settle", "0"]).unwrap();
        assert_eq!((value(&p, "--outputs"), value(&p, "--settle"), value(&p, "--scan-reps")), (7, 0, 5));
    }

    #[test]
    fn parse_args_refuses_an_unknown_flag() {
        let e = parse(&["--output", "7"]).unwrap_err();
        assert!(e.contains("unknown argument \"--output\""), "{e}");
        assert!(parse(&["--", "--quick"]).unwrap_err().contains("unknown argument \"--\""));
    }

    #[test]
    fn parse_args_refuses_a_missing_value() {
        let e = parse(&["--quick", "--scan-reps"]).unwrap_err();
        assert!(e.contains("--scan-reps needs a value"), "{e}");
    }

    #[test]
    fn parse_args_refuses_an_unparsable_value() {
        for bad in ["seven", "-1", "1.5", ""] {
            let e = parse(&["--outputs", bad]).unwrap_err();
            assert!(e.contains("--outputs needs a whole number"), "{bad:?}: {e}");
        }
    }

    #[test]
    fn parse_args_refuses_a_zero_count_but_not_a_zero_settle() {
        for flag in ["--outputs", "--scan-reps", "--build-threads"] {
            let e = parse(&[flag, "0"]).unwrap_err();
            assert!(e.contains(&format!("{flag} must be at least 1")), "{e}");
        }
        assert_eq!(value(&parse(&["--settle", "0"]).unwrap(), "--settle"), 0);
    }

    #[test]
    fn parse_args_refuses_a_repeated_flag() {
        let e = parse(&["--outputs", "7", "--outputs", "9"]).unwrap_err();
        assert!(e.contains("--outputs is given more than once"), "{e}");
        let e = parse(&["--quick", "--quick"]).unwrap_err();
        assert!(e.contains("--quick is given more than once"), "{e}");
    }

    #[test]
    fn the_median_of_an_even_count_is_the_mean_of_the_two_middle_values() {
        assert_eq!(median(&[4.0, 1.0, 3.0, 2.0]), 2.5);
        assert_eq!(median(&[1.0, 2.0]), 1.5);
        // The recorded 4 paired reps of 2026-09-27 (percent saved, from the printed µs): the old harness printed the UPPER
        // middle value, 1.12; the median is the mean of 1.12 and 1.44.
        let saved = [24.54, 1.445, 1.12, 0.21];
        assert!((median(&saved) - 1.2825).abs() < 1e-9, "{}", median(&saved));
    }

    #[test]
    fn the_median_of_an_odd_count_is_the_middle_value_and_of_nothing_is_nan() {
        assert_eq!(median(&[5.0]), 5.0);
        assert_eq!(median(&[9.0, 1.0, 5.0]), 5.0);
        assert!(median(&[]).is_nan());
    }

    #[test]
    fn median_does_not_reorder_its_input() {
        let v = vec![3.0, 1.0, 2.0];
        let _ = median(&v);
        assert_eq!(v, [3.0, 1.0, 2.0]);
    }
}
