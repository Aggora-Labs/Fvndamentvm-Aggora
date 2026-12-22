//! Story 22.21 (D-836, AGC-17 report L12 to L15, M-3, R-2): the view tag's false-positive rate, measured on the PRESENT scheme. Run (from `wallet/`):
//! `cargo test --release --locked --features test-esk --test story_22_21 -- --test-threads=1 --nocapture`. `[CANDIDATE]`; nothing clears I-9.
//!
//! The epic assumed "1 in 256" (the one-byte tag of the replaced D-234 format). Since Story 24.7a the tag is FOUR bytes (`pair::RECIPIENT_TAG_LEN`, `pair::CHANGE_TAG_LEN`),
//! so the expected rate is 2^-32 for each tag compared, and a live scan of any feasible chain shows ZERO false positives, which says nothing about the rate itself. The
//! rate is therefore measured as a PREFIX LADDER: how many of N independent tags agree with a target tag in their first `k` bytes, for `k` = 1 to 4. Each byte must make
//! the count fall by 2^8. The ladder is the measurement; the figure for a whole 4-byte tag is the extrapolation of its first rungs and the rule `2^-8k`, written as such.
//!
//! Two tag families, both through the wallet's own functions: the change tag (`pair::change_tag`, a keyed hash of a commitment) and the recipient tag
//! (`pair::recipient_tag`, a hash of the pair key and a counter). The test prints the four counts and each expectation; the dev copies them into
//! `testnet/results/story-22-21/tag-ladder.txt`.
use wallet::pair::{change_tag, recipient_tag, CHANGE_TAG_LEN, RECIPIENT_TAG_LEN};

/// How many tags are compared. 2^24 takes a few seconds in release. If a run takes more than a minute, lower this to 2^22: every bound below is computed from it.
const N_LOG2: u32 = 24;
const N: u64 = 1 << N_LOG2;

/// A commitment-shaped value: BLAKE2b-256 of a label and a counter, with the top three bits cleared exactly as `enc::note_r` does (so it is a canonical field element).
fn commitment(label: &[u8], i: u64) -> [u8; 32] {
    let mut p = blake2b_simd::Params::new();
    p.hash_length(32);
    let mut st = p.to_state();
    st.update(label);
    st.update(&i.to_le_bytes());
    let mut out: [u8; 32] = st.finalize().as_bytes().try_into().expect("32 bytes");
    out[0] &= 0x1f;
    out
}

/// The expected count at `k` bytes and whether `got` is within the bound the spec states: `E +- 5 sigma` where the count is large, at most `E + 11` where `E` is about 1 (for
/// `N` = 2^24, `k` = 3: at most 12, a Poisson tail below 10^-9), at most 1 where `E` is far below 1 (`k` = 4: `E` = 0.004, two or more has probability about 10^-5 or less).
fn within(k: u32, got: u64) -> (f64, bool) {
    let e = N as f64 / 256f64.powi(k as i32);
    let ok = if e >= 64.0 {
        (got as f64 - e).abs() <= 5.0 * e.sqrt()
    } else if e >= 0.5 {
        // Only sound for E of about 1 or more (N = 2^24 at k = 3 has E = 1): the bound is a Poisson tail of E + 11. At N = 2^22, k = 3 has E = 0.25 and falls to the branch below.
        (got as f64) <= e + 11.0
    } else {
        got <= 1
    };
    (e, ok)
}

fn prefix_matches(a: &[u8], b: &[u8], k: usize) -> bool {
    a[..k] == b[..k]
}

/// Counts, for each `k` in 1..=4, the tags among `N` whose first `k` bytes equal the target's.
fn ladder(target: &[u8], mut tag_of: impl FnMut(u64) -> Vec<u8>) -> [u64; 4] {
    let mut counts = [0u64; 4];
    for i in 0..N {
        let t = tag_of(i);
        // The prefix property: a match at k bytes is a match at every shorter prefix, so stop at the first byte that differs.
        let mut k = 0;
        while k < 4 && prefix_matches(&t, target, k + 1) {
            counts[k] += 1;
            k += 1;
        }
    }
    counts
}

fn report(family: &str, counts: [u64; 4]) {
    println!("tag family {family}: {N} tags compared (2^{N_LOG2})");
    for (idx, got) in counts.into_iter().enumerate() {
        let k = idx as u32 + 1;
        let (e, ok) = within(k, got);
        println!("  first {k} byte(s) equal: {got} found, {e} expected (N / 2^{}), {}", 8 * k, if ok { "within the bound" } else { "OUTSIDE the bound" });
    }
}

#[test]
fn story_22_21_the_tag_prefix_rate_falls_by_two_to_the_eight_a_byte() {
    // The change tag: a fixed change secret `s`, a target from a fixed commitment, N other commitments.
    let s: [u8; 32] = commitment(b"AGC story 22.21 ladder change secret", 0);
    let c0 = commitment(b"AGC story 22.21 ladder target", 0);
    let target = change_tag(&s, &c0);
    let change = ladder(&target, |i| change_tag(&s, &commitment(b"AGC story 22.21 ladder", i)).to_vec());
    report("change_tag", change);

    // The recipient tag: a fixed pair key, a target from ANOTHER pair key's counter 0 (so no counter of this key is the target itself), N counters.
    let key: [u8; 32] = commitment(b"AGC story 22.21 ladder pair key", 0);
    let other: [u8; 32] = commitment(b"AGC story 22.21 ladder other pair key", 0);
    let target = recipient_tag(&other, 0);
    let recipient = ladder(&target, |n| recipient_tag(&key, n).to_vec());
    report("recipient_tag", recipient);

    let full = |c: [u64; 4]| c[3];
    println!(
        "the per-tag false-positive rate of a {RECIPIENT_TAG_LEN}-byte tag is 2^-32 = {:.2e}; found with all four bytes equal: change {} recipient {} of {N} (expected {:.4})",
        2f64.powi(-32),
        full(change),
        full(recipient),
        N as f64 / 2f64.powi(32)
    );
    for (family, counts) in [("change_tag", change), ("recipient_tag", recipient)] {
        for (idx, got) in counts.into_iter().enumerate() {
            let k = idx as u32 + 1;
            let (e, ok) = within(k, got);
            assert!(ok, "{family}: {got} tags agree with the target in {k} byte(s); expected about {e} (N = 2^{N_LOG2}); the rate must fall by 2^8 a byte");
        }
        // The ladder is monotone by construction; it also must not be flat: each rung holds far fewer than the one before.
        assert!(counts[0] > counts[1] && counts[1] > counts[2], "{family}: the rungs do not fall: {counts:?}");
    }
    // What a scan of M foreign outputs against p watched tags is expected to open (the record's table), written here so the figures are the test's.
    for m in [1e6f64, 1e9] {
        for p in [1f64, 100.0] {
            println!("  M = {m:.0e} foreign outputs, p = {p} watched tags: expected false positives {:.3e} (rule of three on a zero count: below {:.1e} a tag compared, M x p = {:.0e} tags)", m * p * 2f64.powi(-32), 3.0 / (m * p), m * p);
        }
    }
}

#[test]
fn story_22_21_the_present_tags_are_four_bytes_and_the_comment_says_so() {
    assert_eq!(RECIPIENT_TAG_LEN, 4, "pair.rs: the recipient tag");
    assert_eq!(CHANGE_TAG_LEN, 4, "pair.rs: the change tag");
    let scan = include_str!("../src/scan.rs");
    for stale in ["1-in-256", "1 in 256", "255 of 256"] {
        assert!(!scan.contains(stale), "wallet/src/scan.rs still says {stale:?}, the replaced one-byte tag's figure");
    }
    // The tags a caller sees are the lengths the constants name.
    let s = [7u8; 32];
    assert_eq!(change_tag(&s, &[0u8; 32]).len(), CHANGE_TAG_LEN);
    assert_eq!(recipient_tag(&s, 0).len(), RECIPIENT_TAG_LEN);
}
