//! Story 18.21, criterion 5: no honest proof is ever refused. `[CANDIDATE]`; nothing clears I-9.
//!
//! The codec refuses the identity in every slot and the verifier refuses two degenerate challenges that gnark computes through. Shown at scale: every honest
//! proof of Story 18.20's criterion 5 (`$AGC_HONEST_DIR/honest-one.tsv` and `honest-two.tsv`, at least 2,000 and 500, 2,500 in all) is accepted under the
//! committed keys, and the identity is counted per slot over the whole corpus (any hit fails: a liveness finding, a payment that cannot be made). The written
//! bound per proof is in the README ("Story 18.21: the bound on refusing an honest proof"). Where the corpus is absent the test checks the committed corpora
//! (16 proofs) and then FAILS on the count, naming the command that makes it (R5, G8).

mod common;
mod story_18_21_support;
use common::*;
use story_18_21_support::*;

use agc_plonk_verifier::{verify, POINT_OFFSETS, POINT_SLOTS};

const MIN_ONE: usize = 2000;
const MIN_TWO: usize = 500;
const MIN_ALL: usize = 2500;

/// The identity's encoding in a slot: flags 01 (any other bits), or 32 zero bytes after the flags (an x = 0 under any flags is no point of BN254's G1: 3 is
/// not a square mod p, so it would be refused as off the curve; counted anyway, so that nothing near the identity is missed).
fn is_identity(slot: &[u8]) -> bool {
    slot[0] & 0xc0 == 0x40 || (slot[0] & 0x3f == 0 && slot[1..].iter().all(|&b| b == 0))
}

fn check(set: &[Material], counts: &mut [u64; 9]) -> (usize, usize) {
    let (one, two) = committed_keys();
    let (mut n1, mut n2) = (0, 0);
    for m in set {
        let vk = if m.shape == Sh::One { &one } else { &two };
        verify(vk, &m.proof, &m.inputs).unwrap_or_else(|e| {
            panic!(
                "LIVENESS FINDING (R6): the honest proof {} ({}) is refused: {e}\n  proof {}\n  inputs {}",
                m.name,
                m.shape.name(),
                hex_encode(&m.proof),
                words_hex(&m.inputs)
            )
        });
        for (s, off) in POINT_OFFSETS.iter().enumerate() {
            counts[s] += u64::from(is_identity(&m.proof[*off..off + 32]));
        }
        if m.shape == Sh::One {
            n1 += 1
        } else {
            n2 += 1
        }
    }
    (n1, n2)
}

#[test]
fn story_18_21_no_honest_proof_is_refused_and_none_carries_the_identity() {
    let mut counts = [0u64; 9];
    let committed = committed_honest();
    let (c1, c2) = check(&committed, &mut counts);
    assert_eq!((c1, c2), (8, 8), "the committed corpora hold 8 honest proofs per shape");
    let (dir, set) = match generated_honest() {
        Ok(x) => x,
        Err(why) => panic!(
            "criterion 5 needs at least {MIN_ALL} honest proofs ({MIN_ONE} one-input, {MIN_TWO} two-input) and finds only the committed {}: {why}",
            c1 + c2
        ),
    };
    let (n1, n2) = check(&set, &mut counts);
    for (s, n) in counts.iter().enumerate() {
        println!("identity in slot {:<18}: {n} of {} honest proofs", POINT_SLOTS[s], n1 + n2 + c1 + c2);
        assert_eq!(*n, 0, "an honest proof carries the identity in slot {}: a LIVENESS FINDING (R6), not a quiet exception", POINT_SLOTS[s]);
    }
    // R2: the counts the criterion fixes
    assert!(n1 >= MIN_ONE, "{n1} one-input honest proofs in {}, the criterion asks {MIN_ONE}. Make them: {HONEST_COMMAND}", dir.display());
    assert!(n2 >= MIN_TWO, "{n2} two-input honest proofs in {}, the criterion asks {MIN_TWO}. Make them: {HONEST_COMMAND}", dir.display());
    assert!(n1 + n2 >= MIN_ALL, "{} honest proofs, the criterion asks {MIN_ALL}", n1 + n2);
    let body = format!(
        "{{\n  \"story\": \"18.21\",\n  \"test\": \"story_18_21_no_honest_proof_is_refused_and_none_carries_the_identity\",\n  \"machine\": {},\n  \"commit\": {},\n  \"date\": {},\n  \"corpus\": {},\n  \"one_input\": {n1},\n  \"two_input\": {n2},\n  \"committed\": {},\n  \"refused\": 0,\n  \"identity_per_slot\": {{{}}}\n}}\n",
        js(&machine()),
        js(&commit()),
        js(&today()),
        js(&dir.display().to_string()),
        c1 + c2,
        POINT_SLOTS.iter().zip(counts).map(|(s, n)| format!("{}: {n}", js(s))).collect::<Vec<_>>().join(", ")
    );
    write_record(&format!("honest-{}-{}.json", machine(), today()), &body);
}
