//! Story 18.21, criterion 3: a SECOND ORACLE that shares no code with gnark or arkworks (`reference/verify_ref.py`, Python, the standard library only,
//! written from the README and not from `src/verify.rs`) gives the Rust verdict on: the committed corpora (every honest proof and every listed case of both
//! keys), every forgery of criterion 2 (and its positive controls), every row of the legal-encoding table, and a sample of 1,000 cases of criterion 1's
//! generator at seed 1. A verdict compares as `accept`, `reject:AlgebraicRelation`, `reject:OpeningCheck` or `reject` (the structural refusals). A
//! difference is a FINDING (R6), never a quiet edit of either side: the failure prints the case, and gnark's verdict through the live oracle when it can be had,
//! so the room can tell a finding about the reference (it differs from BOTH) from a finding about one of the others.
//!
//! `--self-check` runs first: if it fails, the reference is wrong and no verdict of it is believed. `AGC_REF_SAMPLE` (default 1,000) may LOWER the sample for
//! the mutation suite only: a run below 1,000 says so and writes no record, because the criterion's count is not met (R2, R4).

mod common;
mod story_18_21_support;
use common::*;
use story_18_21_support::*;

use agc_plonk_verifier::{verify, POINT_OFFSETS, SCALAR_OFFSETS};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

const SAMPLE: usize = 1000;
const SAMPLE_SEED: u64 = 1;

struct Tally {
    groups: BTreeMap<&'static str, (u64, u64)>, // (cases, of them accepted)
}

impl Tally {
    fn add(&mut self, group: &'static str, accepted: bool) {
        let e = self.groups.entry(group).or_default();
        e.0 += 1;
        e.1 += u64::from(accepted);
    }
}

/// Compare one case; on a difference, panic with everything needed to replay it (and gnark's verdict if the oracle can be had).
fn compare(rf: &mut Reference, id: &str, key_path: &Path, vk: &agc_plonk_verifier::VerifyingKey, what: &str, proof: &[u8], inputs: &[[u8; 32]]) -> bool {
    let rust = verify(vk, proof, inputs);
    let want = rust_verdict(&rust);
    let got_raw = rf.verify(id, proof, inputs);
    let got = normalise(&got_raw);
    if got != want {
        let gnark = std::panic::catch_unwind(|| {
            let mut o = Oracle::spawn(key_path);
            o.accepts(proof, inputs)
        })
        .map(|v| if v { "accept" } else { "reject" }.to_string())
        .unwrap_or_else(|_| "unavailable (the live oracle could not be built or run)".into());
        panic!(
            "REFERENCE DIFFERS (a finding: R6; commit the case with its DW id): {what}\n  key {id} ({})\n  Rust {rust:?} -> {want}\n  reference {got_raw}\n  gnark {gnark}\n  proof {}\n  inputs {}",
            key_path.display(),
            hex_encode(proof),
            words_hex(inputs)
        );
    }
    rust.is_ok()
}

/// The rows of the legal-encoding table (README, "The start gate"), on one honest proof: for every point slot the identity, flags 00, the sign flipped (a
/// legal encoding of the negated point), x >= p and a point off the curve; for every scalar slot `v + r` (or r); every public input `v + r` (or r); the
/// lengths 0, 1, 511, 513, 520; one input short and one too many.
fn legal_encoding_rows(h: &Material) -> Vec<(String, Vec<u8>, Vec<[u8; 32]>)> {
    let mut out = vec![];
    for (s, off) in POINT_OFFSETS.iter().enumerate() {
        let mut p = h.proof.clone();
        p[*off..off + 32].copy_from_slice(&[0u8; 32]);
        p[*off] = 0x40;
        out.push((format!("point {s} identity"), p, h.inputs.clone()));
        let mut p = h.proof.clone();
        p[*off] &= 0x3f;
        out.push((format!("point {s} flags 00"), p, h.inputs.clone()));
        let mut p = h.proof.clone();
        p[*off] ^= 0x40;
        out.push((format!("point {s} sign flipped"), p, h.inputs.clone()));
        let mut p = h.proof.clone();
        let flags = p[*off] & 0xc0;
        p[*off..off + 32].copy_from_slice(&p_be());
        p[*off] |= flags;
        out.push((format!("point {s} x = p"), p, h.inputs.clone()));
        let mut p = h.proof.clone();
        let mut x = [0u8; 32];
        x[31] = 1;
        loop {
            let xi = ark_bn254::Fq::from(u64::from(x[31]));
            use ark_ff::Field;
            if (xi.square() * xi + ark_bn254::Fq::from(3u64)).sqrt().is_none() {
                break;
            }
            x[31] += 1;
        }
        p[*off..off + 32].copy_from_slice(&x);
        p[*off] |= flags;
        out.push((format!("point {s} off the curve"), p, h.inputs.clone()));
    }
    for (s, off) in SCALAR_OFFSETS.iter().enumerate() {
        let mut p = h.proof.clone();
        let v: [u8; 32] = p[*off..off + 32].try_into().unwrap();
        p[*off..off + 32].copy_from_slice(&add_be(&v, &r_be()).unwrap_or_else(r_be));
        out.push((format!("scalar {s} >= r"), p, h.inputs.clone()));
    }
    for k in 0..h.inputs.len() {
        let mut w = h.inputs.clone();
        w[k] = add_be(&w[k], &r_be()).unwrap_or_else(r_be);
        out.push((format!("input {k} >= r"), h.proof.clone(), w));
    }
    for len in [0usize, 1, 511, 513] {
        let mut p = h.proof.clone();
        p.resize(len, 0);
        out.push((format!("length {len}"), p, h.inputs.clone()));
    }
    out.push(("gnark's 520 B form".into(), native_520(&h.proof), h.inputs.clone()));
    out.push(("one input short".into(), h.proof.clone(), h.inputs[..h.inputs.len() - 1].to_vec()));
    let mut more = h.inputs.clone();
    more.push([0u8; 32]);
    out.push(("one input too many".into(), h.proof.clone(), more));
    out
}

#[test]
fn story_18_21_the_reference_verifier_agrees_with_the_rust_verifier() {
    // 1. the self-check FIRST: a reference that fails its known answers is wrong, and nothing it says is believed
    let script = reference_script();
    let st = Command::new(python()).arg("-I").arg(&script).arg("--self-check").status().unwrap_or_else(|e| panic!("python3 {}: {e}", script.display()));
    assert!(st.success(), "the reference's --self-check FAILED: fix the reference before reading any verdict (python3 {} --self-check)", script.display());

    let sample_n: usize = std::env::var("AGC_REF_SAMPLE").ok().map(|v| v.parse().expect("AGC_REF_SAMPLE is a number")).unwrap_or(SAMPLE);
    let mut rf = Reference::spawn();
    let mut t = Tally { groups: BTreeMap::new() };
    let (one, two) = committed_keys();
    rf.key("one", &key_path(Sh::One), 10).expect("the reference reads the committed one-input key");
    rf.key("two", &key_path(Sh::Two), 13).expect("the reference reads the committed two-input key");
    // the reference refuses each committed key for the other shape (its own shape check)
    assert!(rf.key("x", &key_path(Sh::One), 13).is_err() && rf.key("x", &key_path(Sh::Two), 10).is_err(), "the reference's key shape check");
    let pick = |sh: Sh| -> (&'static str, &agc_plonk_verifier::VerifyingKey) { if sh == Sh::One { ("one", &one) } else { ("two", &two) } };

    // 2. the committed corpora: every honest proof and every listed case
    let honest = committed_honest();
    for h in &honest {
        let (id, vk) = pick(h.shape);
        let acc = compare(&mut rf, id, &key_path(h.shape), vk, &format!("honest {}", h.name), &h.proof, &h.inputs);
        assert!(acc, "{}: an honest proof (the control)", h.name);
        t.add("corpora_honest", acc);
    }
    let toy_path = crate::common::corpus_dir().join("vk_toy.bin");
    let toy = agc_plonk_verifier::VerifyingKey::from_bytes(&std::fs::read(&toy_path).expect("corpus/vk_toy.bin")).expect("the toy key");
    rf.key("toy", &toy_path, 10).expect("the reference reads the toy key");
    let c = load_corpus();
    for case in &c.cases {
        let (id, vk, kp) = if case.key == "toy" { ("toy", &toy, toy_path.clone()) } else { ("one", &one, key_path(Sh::One)) };
        let acc = compare(&mut rf, id, &kp, vk, &format!("corpus case {}", case.id), &case.proof, &case.inputs);
        t.add("corpora_cases", acc);
    }
    let text2 = std::fs::read_to_string(corpus2_dir().join("corpus2.txt")).expect("corpus2.txt");
    for l in text2.lines().filter(|l| l.starts_with("case ")) {
        let f: Vec<&str> = l.split_whitespace().collect();
        let sh = if f[4] == "one" { Sh::One } else { Sh::Two };
        let (id, vk) = pick(sh);
        let proof = if f[5] == "-" { vec![] } else { hex_decode(f[5]) };
        let acc = compare(&mut rf, id, &key_path(sh), vk, &format!("corpus2 case {}", f[1]), &proof, &words(f[6]));
        t.add("corpora_cases", acc);
    }

    // 3. every forgery of criterion 2, and the forger's positive controls (accepted)
    for seed in FORGERY_SEEDS {
        let (s, p) = forged_valid(seed);
        let path = test_key_file(&s, seed);
        let id = format!("test{seed}");
        rf.key(&id, &path, 10).expect("the reference reads the test key");
        assert!(compare(&mut rf, &id, &path, &s.vk, &format!("forger control seed {seed}"), &p.to_bytes(), &s.inputs), "the forger's control");
        t.add("forgery_controls", true);
        for row in rows() {
            let (s2, p2, _, _) = forge_row(seed, &row);
            assert_eq!(s2.vkb, s.vkb, "one test key per seed");
            let acc = compare(&mut rf, &id, &path, &s2.vk, &format!("forgery {} {:?}-form seed {seed}", row.element, row.form), &p2.to_bytes(), &s2.inputs);
            assert!(!acc);
            t.add("forgeries", acc);
        }
    }

    // 4. the legal-encoding table, on the first honest proof of each shape
    for sh in [Sh::One, Sh::Two] {
        let h = honest.iter().find(|m| m.shape == sh).expect("an honest proof of the shape");
        let (id, vk) = pick(sh);
        for (what, proof, inputs) in legal_encoding_rows(h) {
            let acc = compare(&mut rf, id, &key_path(sh), vk, &format!("legal-encoding row {what} ({})", sh.name()), &proof, &inputs);
            t.add("legal_encoding_rows", acc);
        }
    }

    // 5. a sample of criterion 1's generator at seed 1
    let sample = sample(SAMPLE_SEED, sample_n);
    for (i, g) in sample.iter().enumerate() {
        let (id, vk) = pick(g.key);
        let acc = compare(&mut rf, id, &key_path(g.key), vk, &format!("generated case {i} at seed {SAMPLE_SEED}: {} ({})", g.class, g.what), &g.proof, &g.inputs);
        t.add("generated_sample", acc);
    }
    let total: u64 = t.groups.values().map(|v| v.0).sum();
    println!("the reference agrees with Rust on {total} cases: {:?}", t.groups);
    assert_eq!(rf.asked, total, "every case was put to the reference");
    if sample_n < SAMPLE {
        println!("NOTICE: AGC_REF_SAMPLE={sample_n} is below the criterion's {SAMPLE}: this run is NOT a criterion-3 record (the mutation suite's short run); no record written");
        return;
    }
    let groups = t.groups.iter().map(|(k, (n, a))| format!("{}: {{\"cases\": {n}, \"accepted\": {a}}}", js(k))).collect::<Vec<_>>().join(", ");
    let body = format!(
        "{{\n  \"story\": \"18.21\",\n  \"test\": \"story_18_21_the_reference_verifier_agrees_with_the_rust_verifier\",\n  \"machine\": {},\n  \"commit\": {},\n  \"date\": {},\n  \"sample_seed\": {SAMPLE_SEED},\n  \"sample\": {sample_n},\n  \"cases\": {total},\n  \"groups\": {{{groups}}},\n  \"differences\": 0\n}}\n",
        js(&machine()),
        js(&commit()),
        js(&today())
    );
    write_record(&format!("reference-{}-{}.json", machine(), today()), &body);
}

/// The reference is never built into anything: no manifest, build script or source of the node, the wallet, the verifier or the fuzzers names it, and it is
/// Python files with a README and nothing else (no Cargo.toml, no build.rs).
#[test]
fn story_18_21_the_reference_is_not_part_of_any_build() {
    let dir = crate_dir().join("reference");
    let mut files: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n != "__pycache__")
        .collect();
    files.sort();
    assert_eq!(files, vec!["README.md".to_string(), "verify_ref.py".to_string()], "plonk-verifier/reference/ holds the reference and its README only");
    let needles = ["verify_ref", "plonk-verifier/reference", "reference/verify_ref", "reference/README"];
    let mut scanned = 0;
    for tree in ["node", "wallet", "plonk-verifier", "fuzz"] {
        let mut out = vec![];
        // the verifier is read from THIS crate's directory (a mutant copy reads its own), the others from the repository
        let base = if tree == "plonk-verifier" { crate_dir() } else { repo_root().join(tree) };
        walk(&base, &mut out);
        for f in out {
            let name = f.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
            // "src" is looked for BELOW the tree's root only: a directory named src above it (the checkout's or a mutant scratch's path) must not count
            let rel = f.strip_prefix(&base).unwrap_or_else(|_| panic!("{} is not under {}", f.display(), base.display()));
            let in_src = rel.components().any(|c| c.as_os_str() == "src");
            if !(name == "Cargo.toml" || name == "build.rs" || (in_src && name.ends_with(".rs"))) {
                continue;
            }
            let text = String::from_utf8_lossy(&std::fs::read(&f).unwrap_or_default()).into_owned();
            scanned += 1;
            for n in needles {
                assert!(!text.contains(n), "{} names the reference verifier ({n:?}): it must never be part of a build", f.display());
            }
        }
    }
    assert!(scanned > 100, "the scan read {scanned} files: the walk is broken");
}

fn walk(at: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(rd) = std::fs::read_dir(at) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let n = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            if n != "target" && n != ".git" && n != "corpus" && n != "seeds" && n != "artifacts" && !p.is_symlink() {
                walk(&p, out);
            }
        } else {
            out.push(p);
        }
    }
}
