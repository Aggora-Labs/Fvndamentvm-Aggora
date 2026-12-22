//! Story 18.21 (criterion 9): the `verify_one` and `verify_two` targets reach the deepest path. Every honest seed (`seeds/verify_{one,two}/py-honest-*`, written by
//! `seed_corpus.py` from the committed corpora) is cut by the targets' own framing (`checks::verify_frame`) and ACCEPTED by `agc_plonk_verifier::verify` under
//! the targets' own committed key (`checks::verify_key`), which parses inside this crate and is the pinned key. If the framing or the key drifted, the fuzzer
//! would spend its time on refusals at the codec and never reach the pairing; this test fails instead. The same seeds also go through the targets' checks
//! (no panic, the allocation guard), as every seed does in `replay.rs`.

use agc_fuzz_targets::{
    checks::{check_verify_one, check_verify_two, verify_frame, verify_key},
    install_guard_allocator,
};
use agc_plonk_verifier::Shape;
use std::path::Path;

install_guard_allocator!();

/// toolchain/pins.env PLONK_VK_SHA256 and PLONK2_VK_SHA256, read from the file (not typed here).
fn pin(name: &str) -> String {
    let pins = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../toolchain/pins.env")).expect("toolchain/pins.env");
    pins.lines().find_map(|l| l.strip_prefix(&format!("{name}="))).map(|v| v.trim().to_string()).unwrap_or_else(|| panic!("pins.env has no {name}"))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn story_18_21_the_verify_targets_accept_every_honest_seed_under_the_committed_key() {
    for (target, shape, n, pin_name, check) in [
        ("verify_one", Shape::OneInput, 10usize, "PLONK_VK_SHA256", check_verify_one as fn(&[u8])),
        ("verify_two", Shape::TwoInput, 13usize, "PLONK2_VK_SHA256", check_verify_two as fn(&[u8])),
    ] {
        let vk = verify_key(shape).unwrap_or_else(|| panic!("{target}: the committed key does not parse inside the fuzz crate"));
        assert_eq!(hex(&vk.fingerprint()), pin(pin_name), "{target}: the compiled-in key is the pinned key");
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("seeds").join(target);
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("{}: {e} (write the seeds: python3 fuzz/seed_corpus.py)", dir.display()))
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.starts_with("py-honest-"))
            .collect();
        names.sort();
        assert_eq!(names.len(), 8, "{target}: the eight honest proofs of the committed corpus are seeds");
        for name in &names {
            let data = std::fs::read(dir.join(name)).expect("seed");
            let (proof, words) = verify_frame(&data, n);
            assert_eq!((proof.len(), words.len()), (512, n), "{target}/{name}: the framing cuts a 512 B proof and {n} words");
            agc_plonk_verifier::verify(vk, proof, &words).unwrap_or_else(|e| panic!("{target}/{name}: an honest seed is refused under the committed key: {e}"));
            check(&data);
        }
    }
}
