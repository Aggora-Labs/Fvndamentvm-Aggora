//! Story 8.1: the Foundation's city permutation (D-66 F3, §19; D-74), tested the way `k_table.bin` and the
//! roster are. `city_permutation.bin` is pulled in with `include_bytes!`: whatever is in git is what is tested.
//! ⛔ The file is never trusted over the derivation.

use phase1_math::permutation::*;
use phase1_math::{CITY_COUNT, TAG_CITY_PERMUTATION};

const ROSTER: &[u8] = include_bytes!("../../../Resources/city-zone-roster.csv");
const FILE: &[u8] = include_bytes!("../city_permutation.bin");
const FILE_SHA: &str = include_str!("../city_permutation.bin.sha256");

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn frozen() -> Vec<u16> {
    permutation_from_le_bytes(FILE).expect("the artifact is 56,828 bytes")
}

fn assert_is_permutation(p: &[u16]) {
    assert_eq!(p.len(), CITY_COUNT);
    let mut seen = vec![false; CITY_COUNT];
    for &c in p {
        assert!(!seen[c as usize], "city {c} appears twice");
        seen[c as usize] = true;
    }
}

#[test]
fn sha256_known_answers() {
    assert_eq!(hex(&sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    assert_eq!(hex(&sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    assert_eq!(
        hex(&sha256(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
    // a two-block message crossing the padding boundary
    assert_eq!(hex(&sha256(&[b'a'; 1_000])), "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3");
    // the padding edges: 55 bytes fits one block, 56 and 64 spill into a second
    assert_eq!(hex(&sha256(&[b'a'; 55])), "9f4390f8d30c2dd92ec9f095b65e2b9ae9b0a925a5258e241c9f1e910f734318");
    assert_eq!(hex(&sha256(&[b'a'; 56])), "b35439a4ac6f0948b6d6f9e3c6af0f5f590ce20f1bde7090ef7970686ec6738a");
    assert_eq!(hex(&sha256(&[b'a'; 64])), "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb");
}

#[test]
fn sha256_of_the_roster_matches_the_rosters_own_pin() {
    // The derivation's seed hashes the whole roster file with this crate's SHA-256. Its pin was made by `sha256sum`,
    // so agreement here ties the hand-rolled hash to a standard one on the exact input the seed absorbs.
    let pin = include_str!("../../../Resources/city-zone-roster.csv.sha256");
    assert_eq!(pin.split_whitespace().next().unwrap(), hex(&sha256(ROSTER)));
}

#[test]
fn permutation_tag_is_registered_and_distinct() {
    assert_eq!(TAG_CITY_PERMUTATION, b"AGC/v1/city-permutation");
    for other in [
        &b"AGC/v1/pk"[..],
        b"AGC/v1/note",
        b"AGC/v1/node",
        b"AGC/v1/nullifier",
        b"AGC/v1/ciphertext",
        phase1_math::TAG_AWARD_COMMIT,
        phase1_math::TAG_PROGRESS_LINK,
    ] {
        assert_ne!(TAG_CITY_PERMUTATION, other);
    }
}

#[test]
fn permutation_is_reproducible_and_matches_the_committed_file() {
    let a = derive_permutation(ROSTER);
    let b = derive_permutation(ROSTER);
    assert_eq!(a, b, "same roster, same permutation, every run");
    assert_is_permutation(&a);
    // ⛔ the file is never trusted over the derivation: a hand edit fails here
    assert_eq!(permutation_to_le_bytes(&a), FILE, "city_permutation.bin differs from the derivation");
    assert_eq!(FILE.len(), PERMUTATION_BYTES);
}

#[test]
fn permutation_file_matches_its_sha256_pin() {
    assert_eq!(FILE_SHA.split_whitespace().next().unwrap(), hex(&sha256(FILE)));
}

#[test]
fn permutation_is_not_the_identity_and_covers_every_roster_row_once() {
    let p = frozen();
    assert_is_permutation(&p);
    assert!(p.iter().enumerate().filter(|(i, &c)| *i == c as usize).count() < 100, "looks unshuffled");
}

#[test]
fn permutation_changes_when_one_roster_byte_changes() {
    let mut r = ROSTER.to_vec();
    let last = r.len() - 2;
    r[last] ^= 1;
    let p = derive_permutation(&r);
    assert_is_permutation(&p);
    assert_ne!(p, frozen());
    assert_ne!(
        hex(&sha256(&permutation_to_le_bytes(&p))),
        FILE_SHA.split_whitespace().next().unwrap(),
        "the committed .sha256 must fail for a different roster"
    );
}

#[test]
fn permutation_hand_edit_is_detected() {
    let mut f = FILE.to_vec();
    f.swap(0, 2);
    f.swap(1, 3); // swap two entries: still a valid permutation, so only the derivation can catch it
    let edited = permutation_from_le_bytes(&f).unwrap();
    assert_is_permutation(&edited);
    assert_ne!(permutation_to_le_bytes(&derive_permutation(ROSTER)), f);
    assert_ne!(hex(&sha256(&f)), FILE_SHA.split_whitespace().next().unwrap());
}

#[test]
fn permutation_parser_rejects_what_is_not_a_permutation() {
    assert!(permutation_from_le_bytes(&FILE[..PERMUTATION_BYTES - 2]).is_none(), "short file");
    let mut longer = FILE.to_vec();
    longer.extend_from_slice(&[0, 0]);
    assert!(permutation_from_le_bytes(&longer).is_none(), "long file");
    for bad in [CITY_COUNT as u16, u16::MAX] {
        let mut f = FILE.to_vec();
        f[..2].copy_from_slice(&bad.to_le_bytes());
        assert!(permutation_from_le_bytes(&f).is_none(), "out-of-range index {bad}");
    }
    let mut dup = FILE.to_vec();
    let (a, b) = (dup[2], dup[3]);
    dup[0] = a;
    dup[1] = b; // entry 0 now repeats entry 1
    assert!(permutation_from_le_bytes(&dup).is_none(), "a city twice");
}

#[test]
fn permutation_epochs_0_and_1_are_positions_0_to_299_and_300_to_599() {
    let p = frozen();
    let g0 = cities_for_epoch(&p, 0);
    let g1 = cities_for_epoch(&p, 1);
    assert_eq!(g0[..], p[0..300]);
    assert_eq!(g1[..], p[300..600]);
}

#[test]
fn permutation_epoch_94_wraps_and_is_never_short() {
    // 28,414 = 94 * 300 + 214: epoch 94 takes the last 214 positions (28,200..28,413), then wraps to the first 86.
    let pos = positions_for_epoch(94);
    assert_eq!(pos.len(), 300);
    let expect: Vec<usize> = (28_200..28_414).chain(0..86).collect();
    assert_eq!(pos.to_vec(), expect);
    let p = frozen();
    let g = cities_for_epoch(&p, 94);
    let expect_c: Vec<u16> = p[28_200..].iter().chain(p[..86].iter()).copied().collect();
    assert_eq!(g.to_vec(), expect_c);
}

#[test]
fn permutation_every_epoch_returns_exactly_300_distinct_cities() {
    let p = frozen();
    for epoch in (0..2_000).chain([u32::MAX as u64, u64::MAX / 300]) {
        let g = cities_for_epoch(&p, epoch);
        assert_eq!(g.len(), 300);
        let mut s: Vec<u16> = g.to_vec();
        s.sort_unstable();
        s.dedup();
        assert_eq!(s.len(), 300, "epoch {epoch}: a city repeated inside one group");
    }
}

#[test]
fn permutation_walk_matches_the_formula_for_large_epochs() {
    // (epoch * 300 + i) mod 28,414, in 128-bit so the model itself cannot overflow
    for epoch in [0u64, 1, 94, 2_377, 14_207, 1_000_003, u64::MAX] {
        let pos = positions_for_epoch(epoch);
        for (i, &q) in pos.iter().enumerate() {
            assert_eq!(q as u128, (epoch as u128 * 300 + i as u128) % 28_414);
        }
    }
}

#[test]
fn permutation_epoch_14207_repeats_epoch_0_and_never_reshuffles() {
    let p = frozen();
    assert_eq!(cities_for_epoch(&p, 14_207), cities_for_epoch(&p, 0));
    assert_eq!(positions_for_epoch(14_207)[..], (0..300).collect::<Vec<_>>()[..]);
    assert_eq!(cities_for_epoch(&p, 14_208), cities_for_epoch(&p, 1));
    // and not before: 14,207 is the first return (gcd(28,414, 300) = 2, and 28,414 / 2 = 14,207)
    for e in 1..14_207 {
        assert_ne!(positions_for_epoch(e)[0], 0, "returned to position 0 early at epoch {e}");
    }
}

#[test]
fn permutation_one_cycle_covers_every_city_exactly_150_times() {
    // 14,207 epochs * 300 seats = 4,262,100 = 150 * 28,414: one full cycle is 150 laps.
    let p = frozen();
    let mut count = vec![0u32; CITY_COUNT];
    for e in 0..14_207 {
        for c in cities_for_epoch(&p, e) {
            count[c as usize] += 1;
        }
    }
    assert!(count.iter().all(|&n| n == 150), "every city exactly 150 times in epochs 0..14,206");
}

#[test]
fn permutation_any_lap_window_covers_every_city_once() {
    // A lap is 28,414 consecutive seats = 94 107/150 epochs. Epochs are whole, so take the seat stream from
    // any starting epoch and any starting offset within it.
    let p = frozen();
    for start_epoch in [0u64, 1, 57, 94, 200, 2_377, 14_207, 10_000] {
        for offset in [0usize, 1, 150, 299] {
            let mut seats: Vec<u16> = Vec::new();
            let mut e = start_epoch;
            while seats.len() < offset + CITY_COUNT {
                seats.extend_from_slice(&cities_for_epoch(&p, e));
                e += 1;
            }
            let mut count = vec![0u32; CITY_COUNT];
            for &c in &seats[offset..offset + CITY_COUNT] {
                count[c as usize] += 1;
            }
            assert!(count.iter().all(|&n| n == 1), "lap from epoch {start_epoch}+{offset} is not exact");
        }
    }
}

#[test]
fn permutation_cannot_select_the_foundation() {
    // The Foundation is not a roster row: every selectable value is a roster index below CITY_COUNT.
    let p = frozen();
    for e in 0..14_207 {
        assert!(cities_for_epoch(&p, e).iter().all(|&c| (c as usize) < CITY_COUNT));
    }
    assert_eq!(CITY_COUNT, 28_414);
}
