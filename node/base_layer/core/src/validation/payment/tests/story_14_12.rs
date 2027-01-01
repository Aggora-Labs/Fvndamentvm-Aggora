// Copyright 2026. The AggoraCoin Project
//
// Story 14.12 (D-815 §4): **a bounded memory of passed proofs, and a block's proofs checked in parallel.** The memory answers "this exact (key, shape, proof, words)
// verified" and nothing wider; the parallel path's verdict is the one-at-a-time path's, by list position, never by arrival. Real proofs (the committed corpora) for the
// differential and the key, the stand-in for the state machine. No timing in an asserting test (Jean's form); the speed figure is the `#[ignore]`d measurement.
//   cd node && cargo test --release -p tari_core --lib story_14_12 -- --test-threads=1
use super::*;
use crate::{
    chain_storage::{
        agc_state::{AgcStateError, PaymentCheck},
        nullifiers::NullifierSet,
        roots::RootWindow,
    },
    validation::payment::{standin_proof, standin_proof_salted},
};

const CORPUS1: &str = include_str!("../../../../../../../plonk-verifier/corpus/payments.txt");
const CORPUS2: &str = include_str!("../../../../../../../plonk-verifier/corpus/payments2.txt");
const REGISTRY: &str = include_str!("../../../../../../../circuits/plonk/REGISTRY.md");

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

fn words_of(s: &str) -> Vec<Field> {
    s.split(',').map(|w| <[u8; 32]>::try_from(unhex(w)).unwrap()).collect()
}

fn lines(corpus: &str) -> Vec<(String, Vec<u8>, Vec<Field>)> {
    corpus
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split(' ').collect();
            (f[1].to_string(), unhex(f[2]), words_of(f[3]))
        })
        .collect()
}

fn one_input_corpus() -> Vec<(String, PaymentTransaction, Vec<Field>)> {
    lines(CORPUS1).into_iter().map(|(n, w, words)| (n, PaymentTransaction::from_wire_bytes(&w).expect("decodes"), words)).collect()
}

fn two_input_corpus() -> Vec<(String, TwoInputPayment, Vec<Field>)> {
    lines(CORPUS2).into_iter().map(|(n, w, words)| (n, TwoInputPayment::from_wire_bytes(&w).expect("decodes"), words)).collect()
}

/// The corpus's one-input payment at the fee floor: it passes the whole `validate` at its own epoch.
fn floor_one() -> (String, PaymentTransaction, Vec<Field>) {
    one_input_corpus().into_iter().find(|p| p.0 == "valid_at_floor").expect("valid_at_floor")
}

fn real() -> PaymentValidator {
    let mut v = PaymentValidator::new().expect("the real validator");
    v.set_blocks_per_epoch(1);
    v
}

fn fingerprint_of(v: &PaymentValidator, shape: Shape) -> [u8; 32] {
    v.proof_check.fingerprint(shape)
}

/// Roots holding `roots` at the heights ending at `tip`, and an empty nullifier set at `tip`.
fn state_at(tip: u64, roots: &[Field]) -> (RootWindow, NullifierSet) {
    let mut w = RootWindow::in_memory();
    for (i, r) in roots.iter().enumerate() {
        w.push(tip + 1 - roots.len() as u64 + i as u64, *r).unwrap();
    }
    let mut n = NullifierSet::in_memory();
    n.begin_block(tip).unwrap();
    n.commit_block().unwrap();
    (w, n)
}

fn words10(n: u8) -> Vec<Field> {
    (0..10).map(|i| [n.wrapping_add(i as u8); 32]).collect::<Vec<_>>().into_iter().map(|mut w| {
        w[0] &= 0x1F;
        w
    }).collect()
}

// ---- T4: the key -----------------------------------------------------------------------------------------------------------------------

/// A change of SHAPE is a different key (and the fingerprint is part of it: another key never answers).
#[test]
fn story_14_12_a_change_of_shape_is_a_miss() {
    let v = real();
    let (_, tx, words) = floor_one();
    let (fp1, fp2) = (fingerprint_of(&v, Shape::OneInput), fingerprint_of(&v, Shape::TwoInput));
    assert_ne!(fp1, fp2, "two keys, two fingerprints");
    let k = ProofMemory::key(&fp1, Shape::OneInput, &tx.proof, &words);
    assert_ne!(k, ProofMemory::key(&fp1, Shape::TwoInput, &tx.proof, &words), "the shape byte is in the key");
    assert_ne!(k, ProofMemory::key(&fp2, Shape::OneInput, &tx.proof, &words), "the fingerprint is in the key");
    // Through the validator: a pass under the one-input shape never answers for the two-input shape.
    let mut v = real();
    let memory = v.proof_memory();
    assert_eq!(v.verify_remembering(Shape::OneInput, &tx.proof, &words), Ok(()));
    assert_eq!((memory.stats().verified, memory.len()), (1, 1));
    assert!(v.verify_remembering(Shape::TwoInput, &tx.proof, &words).is_err());
    assert_eq!((memory.stats().verified, memory.stats().hits, memory.len()), (2, 0, 1), "a miss, checked, refused, never remembered");
}

#[test]
fn story_14_12_a_change_of_one_proof_byte_is_a_miss() {
    let v = real();
    let fp = fingerprint_of(&v, Shape::OneInput);
    let (_, tx, words) = floor_one();
    let k = ProofMemory::key(&fp, Shape::OneInput, &tx.proof, &words);
    let len = tx.proof.len();
    for at in [0, 1, len / 3, len / 2, len - 2, len - 1] {
        let mut p = tx.proof.clone();
        p[at] ^= 1;
        assert_ne!(k, ProofMemory::key(&fp, Shape::OneInput, &p, &words), "byte {at}");
    }
    // A proof one byte longer or shorter is another key too (the length is in the preimage).
    let mut longer = tx.proof.clone();
    longer.push(0);
    assert_ne!(k, ProofMemory::key(&fp, Shape::OneInput, &longer, &words));
    assert_ne!(k, ProofMemory::key(&fp, Shape::OneInput, &tx.proof[..len - 1], &words));
    // Through `validate`: the honest payment passes and is remembered; the same payment with one proof byte changed is a miss, is verified and is refused.
    let mut v = real();
    let memory = v.proof_memory();
    let height = u64::from(tx.epoch);
    let (roots, nulls) = state_at(height - 1, &[tx.root]);
    assert_eq!(v.validate(&tx, height, &roots, &nulls), Ok(()));
    assert_eq!(memory.stats().verified, 1);
    assert_eq!(v.validate(&tx, height, &roots, &nulls), Ok(()));
    assert_eq!((memory.stats().verified, memory.stats().hits), (1, 1), "the same payment again is a hit");
    // Story 16.40 (D-926 item 2): the verifier-reaching property. The flipped bytes are the trailing bytes of the scalar `ShiftedOpening.claimed` (bytes 480 to
    // 511): a change of one in a scalar stays canonical (all but certainly), so the codec lets the proof through and the VERIFIER is reached whatever the corpus
    // holds. A flip inside a point slot is data-dependent (the x may not be on the curve and the codec refuses first), which is why the codec's order is asserted
    // by the separate test below. This loop catches a validator that remembers or passes a changed proof. A flip the codec refuses FAILS the test; it never skips.
    for at in [len - 1, len - 2] {
        let mut bad = tx.clone();
        bad.proof[at] ^= 1;
        assert!(bad.check_proof_encoding().is_ok(), "byte {at}: the flip must stay decodable so the verifier is reached");
        let before = memory.stats();
        assert!(v.validate(&bad, height, &roots, &nulls).is_err(), "byte {at}: refused");
        let after = memory.stats();
        assert_eq!((after.verified, after.hits, after.inserted), (before.verified + 1, before.hits, before.inserted), "byte {at}: a miss, checked, not inserted");
    }
}

/// Story 16.40 (D-926 item 2): the codec runs BEFORE the verifier and the memory. A corrupt point (the first byte of each of the nine point slots OR-ed with
/// `0x3F`: the flag bits are kept and x >= 0x3F00.. > p, whatever the rest) is refused as `ProofDecodeRejected(PointXNotCanonical { slot })`, naming its slot, and
/// no verifier call is counted. This catches a validator that reaches the verifier (or the memory) with bytes the codec refuses.
#[test]
fn story_14_12_a_corrupt_point_slot_is_refused_by_the_codec_before_any_verifier_call() {
    let (_, tx, _words) = floor_one();
    let mut v = real();
    let memory = v.proof_memory();
    let height = u64::from(tx.epoch);
    let (roots, nulls) = state_at(height - 1, &[tx.root]);
    assert_eq!(agc_plonk_verifier::POINT_OFFSETS.len(), agc_plonk_verifier::POINT_SLOTS.len());
    for (i, &offset) in agc_plonk_verifier::POINT_OFFSETS.iter().enumerate() {
        let mut bad = tx.clone();
        bad.proof[offset] |= 0x3F;
        let before = memory.stats();
        assert_eq!(
            v.validate(&bad, height, &roots, &nulls),
            Err(RejectReason::ProofDecodeRejected(agc_plonk_verifier::Error::PointXNotCanonical { slot: agc_plonk_verifier::POINT_SLOTS[i] })),
            "slot {}: refused by the codec, naming the slot",
            agc_plonk_verifier::POINT_SLOTS[i]
        );
        let after = memory.stats();
        assert_eq!((after.verified, after.hits, after.inserted), (before.verified, before.hits, before.inserted), "slot {}: no verifier call is counted", agc_plonk_verifier::POINT_SLOTS[i]);
    }
}

#[test]
fn story_14_12_a_change_of_one_public_word_is_a_miss() {
    // Every one of the 10 words and every one of the 13, one bit, on the key function.
    let v = real();
    let (_, tx1, w1) = floor_one();
    let (_, tx2, w2) = two_input_corpus().remove(0);
    for (shape, proof, words) in [(Shape::OneInput, &tx1.proof, &w1), (Shape::TwoInput, &tx2.proof, &w2)] {
        assert_eq!(words.len(), shape.public_inputs());
        let fp = fingerprint_of(&v, shape);
        let k = ProofMemory::key(&fp, shape, proof, words);
        for i in 0..words.len() {
            let mut w = words.clone();
            w[i][31] ^= 1;
            assert_ne!(k, ProofMemory::key(&fp, shape, proof, &w), "{shape:?} word {i}");
        }
        // The word COUNT is in the key: the same words cut short, or padded, are another key.
        assert_ne!(k, ProofMemory::key(&fp, shape, proof, &words[..words.len() - 1]));
        let mut padded = words.clone();
        padded.push([0u8; 32]);
        assert_ne!(k, ProofMemory::key(&fp, shape, proof, &padded));
    }
    // Through the verifier path: after a pass, each changed word is a miss, is verified and is refused, and is never inserted.
    for (shape, proof, words) in [(Shape::OneInput, &tx1.proof, &w1), (Shape::TwoInput, &tx2.proof, &w2)] {
        let mut v = real();
        let memory = v.proof_memory();
        assert_eq!(v.verify_remembering(shape, proof, words), Ok(()));
        for i in 0..words.len() {
            let mut w = words.clone();
            w[i][31] ^= 1;
            let before = memory.stats();
            assert!(v.verify_remembering(shape, proof, &w).is_err(), "{shape:?} word {i}: refused");
            let after = memory.stats();
            assert_eq!((after.verified, after.hits, after.inserted), (before.verified + 1, before.hits, before.inserted), "{shape:?} word {i}");
        }
        assert_eq!(memory.len(), 1);
    }
    // And through `validate`: a changed fee is a changed word (D-25's fee is public), refused as a miss.
    let mut v = real();
    let memory = v.proof_memory();
    let height = u64::from(tx1.epoch);
    let (roots, nulls) = state_at(height - 1, &[tx1.root]);
    assert_eq!(v.validate(&tx1, height, &roots, &nulls), Ok(()));
    let richer = PaymentTransaction { fee: tx1.fee + 1, ..tx1.clone() };
    assert!(v.validate(&richer, height, &roots, &nulls).is_err());
    assert_eq!((memory.stats().verified, memory.stats().hits, memory.len()), (2, 0, 1));
}

/// Two proofs of ONE statement are two keys: the memory is not keyed on the statement, the nullifier or the transaction id.
#[test]
fn story_14_12_the_key_is_not_the_transaction_id() {
    let mut v = PaymentValidator::standin();
    let memory = v.proof_memory();
    let words = words10(3);
    let (a, b) = (standin_proof_salted(&words, "a"), standin_proof_salted(&words, "b"));
    assert_ne!(a, b);
    assert_eq!(v.verify_remembering(Shape::OneInput, &a, &words), Ok(()));
    assert_eq!(v.verify_remembering(Shape::OneInput, &b, &words), Ok(()));
    assert_eq!((memory.stats().verified, memory.stats().inserted, memory.len()), (2, 2, 2), "two proofs, two entries, both verified");
    assert_eq!(v.verify_remembering(Shape::OneInput, &a, &words), Ok(()));
    assert_eq!(v.verify_remembering(Shape::OneInput, &b, &words), Ok(()));
    assert_eq!((memory.stats().verified, memory.stats().hits), (2, 2));
}

#[test]
fn story_14_12_a_failed_check_is_never_remembered() {
    let mut v = PaymentValidator::standin();
    let memory = v.proof_memory();
    let words = words10(4);
    let mut bad = standin_proof(&words);
    bad[256 + 31] ^= 1; // a canonical proof of another statement
    for n in 1..=3 {
        assert_eq!(v.verify_remembering(Shape::OneInput, &bad, &words), Err(RejectReason::ProofVerificationFailed));
        assert_eq!((memory.stats().verified, memory.len()), (n, 0), "checked again every time, never inserted");
    }
    // A decode refusal is no different.
    let junk = vec![0xFFu8; 512];
    assert!(matches!(v.verify_remembering(Shape::OneInput, &junk, &words), Err(RejectReason::ProofDecodeRejected(_))));
    assert!(matches!(v.verify_remembering(Shape::OneInput, &junk, &words), Err(RejectReason::ProofDecodeRejected(_))));
    assert_eq!((memory.stats().verified, memory.stats().inserted, memory.len()), (5, 0, 0));
}

#[test]
fn story_14_12_a_fault_is_never_remembered() {
    let mut v = PaymentValidator::faulting();
    let memory = v.proof_memory();
    let words = words10(5);
    let p = standin_proof(&words);
    for n in 1..=2 {
        assert!(matches!(v.verify_remembering(Shape::OneInput, &p, &words), Err(RejectReason::VerifierUnavailable(_))));
        assert_eq!((memory.stats().verified, memory.len()), (n, 0));
    }
}

#[test]
fn story_14_12_the_memory_is_bounded_and_an_evicted_entry_is_checked_again() {
    let memory = ProofMemory::with_test_capacity(3);
    let v = PaymentValidator::standin().with_memory(memory.clone());
    let all: Vec<(Vec<Field>, Vec<u8>)> = (0..5u8).map(|n| (words10(n * 20), standin_proof(&words10(n * 20)))).collect();
    for (w, p) in &all[..3] {
        assert_eq!(v.verify_remembering(Shape::OneInput, p, w), Ok(()));
    }
    // A hit touches entry 0, so entry 1 is the least recently used.
    assert_eq!(v.verify_remembering(Shape::OneInput, &all[0].1, &all[0].0), Ok(()));
    assert_eq!(memory.stats().hits, 1);
    for (w, p) in &all[3..4] {
        assert_eq!(v.verify_remembering(Shape::OneInput, p, w), Ok(()));
    }
    assert_eq!((memory.len(), memory.stats().evicted), (3, 1));
    let verified = memory.stats().verified;
    assert_eq!(v.verify_remembering(Shape::OneInput, &all[0].1, &all[0].0), Ok(()));
    assert_eq!(memory.stats().verified, verified, "the touched entry survived");
    assert_eq!(v.verify_remembering(Shape::OneInput, &all[1].1, &all[1].0), Ok(()));
    assert_eq!(memory.stats().verified, verified + 1, "the evicted one is simply checked again");
    for (w, p) in &all {
        let _ = v.verify_remembering(Shape::OneInput, p, w);
    }
    assert!(memory.len() <= 3, "never past its capacity");
    assert!(PROOF_MEMORY_ENTRIES as u128 >= DEFAULT_MEMPOOL_MAX_BYTES / PAIR_WIRE_LEN as u128);
}

#[test]
fn story_14_12_a_poisoned_lock_is_a_miss_and_no_insert() {
    let memory = ProofMemory::with_test_capacity(8);
    memory.poison_for_test();
    let v = PaymentValidator::standin().with_memory(memory.clone());
    let words = words10(9);
    let p = standin_proof(&words);
    for n in 1..=2 {
        assert_eq!(v.verify_remembering(Shape::OneInput, &p, &words), Ok(()), "the verdict is still the verifier's");
        assert_eq!((memory.stats().verified, memory.stats().hits, memory.len()), (n, 0, 0));
    }
}

#[test]
fn story_14_12_the_domain_is_registered_and_distinct() {
    let d = std::str::from_utf8(PROOF_MEMORY_DOMAIN).unwrap();
    assert_eq!(d, "agc-verified-proof-v1");
    assert!(REGISTRY.contains(d), "circuits/plonk/REGISTRY.md registers {d}");
    assert_ne!(PROOF_MEMORY_DOMAIN, b"agc-bad-block-v1");
    assert_ne!(PROOF_MEMORY_DOMAIN, b"agc-seed-key");
}

// ---- T5: the block path, real proofs ---------------------------------------------------------------------------------------------------------

/// The one-at-a-time path: forwards the single checks and keeps the trait's default `check_block_payments`.
struct Sequential(PaymentValidator);

impl PaymentCheck for Sequential {
    fn set_blocks_per_epoch(&mut self, n: u64) {
        self.0.set_blocks_per_epoch(n);
    }

    fn check(&mut self, tx: &PaymentTransaction, height: u64, roots: &RootWindow, nullifiers: &NullifierSet) -> Result<(), RejectReason> {
        self.0.validate(tx, height, roots, nullifiers)
    }

    fn check_two_input(&mut self, tx: &TwoInputPayment, height: u64, roots: &RootWindow, nullifiers: &NullifierSet) -> Result<(), RejectReason> {
        self.0.validate_two_input(tx, height, roots, nullifiers)
    }
}

fn same(a: &Result<(), AgcStateError>, b: &Result<(), AgcStateError>, what: &str) {
    assert_eq!(format!("{a:?}"), format!("{b:?}"), "{what}");
    if let (Err(x), Err(y)) = (a, b) {
        assert_eq!((x.is_the_blocks_fault(), x.is_this_nodes_fault()), (y.is_the_blocks_fault(), y.is_this_nodes_fault()), "{what}");
    }
}

/// Payments of the two corpora grouped by epoch: the blocks whose cheap checks agree at one height.
fn groups() -> Vec<(u64, Vec<PaymentTransaction>, Vec<TwoInputPayment>)> {
    let mut epochs: Vec<u64> = one_input_corpus().iter().map(|p| u64::from(p.1.epoch)).chain(two_input_corpus().iter().map(|p| u64::from(p.1.epoch))).collect();
    epochs.sort_unstable();
    epochs.dedup();
    epochs
        .into_iter()
        .map(|e| {
            let ones = one_input_corpus().into_iter().filter(|p| u64::from(p.1.epoch) == e).map(|p| p.1).collect();
            let twos = two_input_corpus().into_iter().filter(|p| u64::from(p.1.epoch) == e).map(|p| p.1).collect();
            (e, ones, twos)
        })
        .collect()
}

fn window_for(epoch: u64, ones: &[PaymentTransaction], twos: &[TwoInputPayment], spent: &[Field]) -> (RootWindow, NullifierSet) {
    let mut roots: Vec<Field> = ones.iter().map(|t| t.root).chain(twos.iter().map(|t| t.root)).collect();
    roots.sort();
    roots.dedup();
    let (w, _) = state_at(epoch - 1, &roots);
    let mut n = NullifierSet::in_memory();
    n.begin_block(epoch - 1).unwrap();
    let mut seen = Vec::new();
    for s in spent {
        if !seen.contains(s) {
            seen.push(*s);
            n.insert_if_absent(*s).unwrap();
        }
    }
    n.commit_block().unwrap();
    (w, n)
}

fn compare(epoch: u64, ones: &[PaymentTransaction], twos: &[TwoInputPayment], spent: &[Field], what: &str) {
    let (roots, nulls) = window_for(epoch, ones, twos, spent);
    let mut par = real().with_forced_workers(4);
    let mut seq = Sequential(real());
    let got = par.check_block_payments(ones, twos, epoch, &roots, &nulls);
    let want = seq.check_block_payments(ones, twos, epoch, &roots, &nulls);
    same(&got, &want, what);
}

#[test]
fn story_14_12_parallel_equals_sequential_on_every_corpus_block() {
    let groups = groups();
    assert!(!groups.is_empty());
    for (epoch, ones, twos) in &groups {
        let honest = format!("epoch {epoch}: the corpus block as it is");
        compare(*epoch, ones, twos, &[], &honest);
        // The same block with every payment repeated: more jobs than workers, every one a miss on a cold memory.
        let (ones2, twos2): (Vec<_>, Vec<_>) = (ones.iter().cycle().take(ones.len() * 3).cloned().collect(), twos.iter().cycle().take(twos.len() * 3).cloned().collect());
        compare(*epoch, &ones2, &twos2, &[], &format!("epoch {epoch}: repeated"));
        // One or two positions made bad, of each kind, over the positions of the block (one-input list, then two-input).
        let n = ones2.len() + twos2.len();
        let corrupt = |kind: usize, p: usize, ones: &mut Vec<PaymentTransaction>, twos: &mut Vec<TwoInputPayment>, spent: &mut Vec<Field>| {
            let (is_one, i) = if p < ones.len() { (true, p) } else { (false, p - ones.len()) };
            match (kind, is_one) {
                (0, true) => ones[i].proof[100] ^= 1,
                (0, false) => twos[i].proof[100] ^= 1,
                (1, true) => ones[i].fee += 1,
                (1, false) => twos[i].fee += 1,
                (2, true) => spent.push(ones[i].nullifier),
                (2, false) => spent.push(twos[i].nf_a),
                (_, true) => ones[i].root = [0xAB; 32],
                (_, false) => twos[i].root = [0xAB; 32],
            }
        };
        for i in 0..n {
            for kind_i in 0..4 {
                let (mut o, mut t, mut s) = (ones2.clone(), twos2.clone(), Vec::new());
                corrupt(kind_i, i, &mut o, &mut t, &mut s);
                compare(*epoch, &o, &t, &s, &format!("epoch {epoch}: position {i} kind {kind_i}"));
                for j in (i + 1)..n {
                    for kind_j in [0usize, 2] {
                        let (mut o2, mut t2, mut s2) = (o.clone(), t.clone(), s.clone());
                        corrupt(kind_j, j, &mut o2, &mut t2, &mut s2);
                        compare(*epoch, &o2, &t2, &s2, &format!("epoch {epoch}: positions {i}/{j} kinds {kind_i}/{kind_j}"));
                    }
                }
            }
        }
    }
}

/// Jean's miss case through the validator, on payments that pass the whole `validate` at their epoch: a cold memory, every lookup a miss, every proof verified; the
/// second time, all hits and nothing verified.
#[test]
fn story_14_12_a_block_checked_twice_is_verified_once() {
    let mut passing: Option<(u64, Vec<PaymentTransaction>, Vec<TwoInputPayment>)> = None;
    for (epoch, ones, twos) in groups() {
        let (roots, nulls) = window_for(epoch, &ones, &twos, &[]);
        let mut v = real();
        let ones: Vec<_> = ones.into_iter().filter(|t| v.validate(t, epoch, &roots, &nulls).is_ok()).collect();
        let twos: Vec<_> = twos.into_iter().filter(|t| v.validate_two_input(t, epoch, &roots, &nulls).is_ok()).collect();
        if passing.as_ref().map_or(true, |p| p.1.len() + p.2.len() < ones.len() + twos.len()) {
            passing = Some((epoch, ones, twos));
        }
    }
    let (epoch, ones, twos) = passing.unwrap();
    let n = (ones.len() + twos.len()) as u64;
    assert!(n >= 1, "the corpus has a payment that passes");
    let (roots, nulls) = window_for(epoch, &ones, &twos, &[]);
    let mut v = real().with_forced_workers(4);
    let memory = v.proof_memory();
    assert_eq!(v.check_block_payments(&ones, &twos, epoch, &roots, &nulls).map_err(|e| format!("{e:?}")), Ok(()));
    let cold = memory.stats();
    assert_eq!((cold.verified, cold.hits, cold.inserted), (n, 0, n));
    assert_eq!(v.check_block_payments(&ones, &twos, epoch, &roots, &nulls).map_err(|e| format!("{e:?}")), Ok(()));
    let warm = memory.stats();
    assert_eq!((warm.verified, warm.hits), (n, n), "the second check is all hits");
}

/// `#[ignore]`d measurement: real proofs, 1 vs 4 workers (medians of 5 runs), on this machine.
#[test]
#[ignore]
fn story_14_12_measure_parallel_speedup() {
    let base = floor_one().1;
    let epoch = u64::from(base.epoch);
    let block: Vec<PaymentTransaction> = (0..64).map(|_| base.clone()).collect();
    let (roots, nulls) = window_for(epoch, &block, &[], &[]);
    let median = |workers: usize| {
        let mut times: Vec<f64> = (0..5)
            .map(|_| {
                let mut v = real().with_forced_workers(workers);
                let t = std::time::Instant::now();
                assert!(v.check_block_payments(&block, &[], epoch, &roots, &nulls).is_ok());
                t.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        times.sort_by(|a, b| a.partial_cmp(b).unwrap());
        times[2]
    };
    let (one, four) = (median(1), median(4));
    println!("story 14.12 measurement: 64 proofs, 1 worker {one:.1} ms ({:.2} ms a proof), 4 workers {four:.1} ms, speedup x{:.2}; cores {:?}", one / 64.0, four / one, std::thread::available_parallelism());
}

/// A panic in the verifier on a path that runs on the calling thread (fewer than 8 misses, no knobs: inline) is this node's fault, never an unwind.
#[test]
fn story_14_12_a_panic_on_the_inline_path_is_the_nodes_fault() {
    let on = std::sync::Arc::new(std::sync::Mutex::new(None));
    let mut v = PaymentValidator::panicking(on.clone());
    v.set_blocks_per_epoch(1);
    let words = words10(7);
    let proof = standin_proof(&words);
    *on.lock().unwrap() = Some(proof.clone());
    // The block-level inline path through a job list of one: build it from a real corpus payment's shape is unnecessary; the verifier is the stand-in.
    assert_eq!(v.worker_count(3), 0, "no knobs, fewer than the minimum: inline");
    let r = super::verify_contained(&v.proof_check, Shape::OneInput, &proof, &words);
    assert_eq!(r, Err(agc_plonk_verifier::Error::Internal));
    assert!(matches!(map_verify_error(r.unwrap_err()), RejectReason::VerifierUnavailable(_)));
    *on.lock().unwrap() = None;
    assert_eq!(super::verify_contained(&v.proof_check, Shape::OneInput, &proof, &words), Ok(()));
}

#[test]
fn story_14_12_the_worker_count_rule() {
    use super::{worker_count_for, MAX_VERIFY_WORKERS, PARALLEL_MIN_JOBS};
    assert_eq!(worker_count_for(PARALLEL_MIN_JOBS - 1, 8), 0, "7 jobs: inline");
    assert_eq!(worker_count_for(PARALLEL_MIN_JOBS, 8), 1, "8 jobs: one worker, which is inline");
    for jobs in PARALLEL_MIN_JOBS + 1..=2 * PARALLEL_MIN_JOBS {
        assert_eq!(worker_count_for(jobs, 8), 2, "{jobs} jobs: ceil(jobs / 8) = 2 workers");
    }
    let w = worker_count_for(64, 8);
    assert!(w > 1 && w <= MAX_VERIFY_WORKERS, "{w}");
    assert_eq!(worker_count_for(10_000, 64), MAX_VERIFY_WORKERS, "the cap");
}

// ---- The chain-model watchdog sees the proofs being checked --------------------------------------------------------------------------------

/// `n` different one-input payments that pass every check at one height under the stand-in.
fn standin_block(n: u8) -> (u64, Vec<PaymentTransaction>, RootWindow, NullifierSet) {
    let base = floor_one().1;
    let height = u64::from(base.epoch);
    let block: Vec<PaymentTransaction> = (0..n).map(|i| PaymentTransaction { nullifier: [i; 32], ..base.clone() }.sealed_standin()).collect();
    let (roots, nulls) = window_for(height, &block, &[], &[]);
    (height, block, roots, nulls)
}

#[test]
fn every_proof_checked_for_a_block_is_one_heartbeat() {
    use crate::chain_storage::chain_model_watchdog::{install, Heartbeat};
    let (height, block, roots, nulls) = standin_block(24);
    let paths = [
        ("four workers", PaymentValidator::standin().with_forced_workers(4)),
        ("no worker can start", PaymentValidator::standin().with_failing_spawns()),
        ("inline", PaymentValidator::standin().with_forced_workers(1)),
    ];
    for (path, mut v) in paths {
        v.set_blocks_per_epoch(1);
        let heartbeat = std::sync::Arc::new(Heartbeat::new());
        let _installed = install(heartbeat.clone());
        assert_eq!(v.validate_block(&block, &[], height, &roots, &nulls), Ok(()), "{path}");
        assert_eq!(heartbeat.beats(), 24, "{path}");
        assert_eq!(v.validate_block(&block, &[], height, &roots, &nulls), Ok(()), "{path}");
        assert_eq!(heartbeat.beats(), 24, "{path}: a remembered proof is not checked again, so it is no progress");
    }
}

#[test]
fn a_proof_check_that_hangs_still_trips_the_watchdog() {
    use std::{
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
        time::{Duration, Instant},
    };

    use crate::chain_storage::{
        chain_model_driver::ChainModelFatal,
        chain_model_watchdog::{install, spawn_watchdog, Heartbeat},
    };

    let (height, block, roots, nulls) = standin_block(24);
    let released = Arc::new(AtomicBool::new(false));
    let mut v = PaymentValidator::hanging(block[5].proof.clone(), released.clone()).with_forced_workers(4);
    v.set_blocks_per_epoch(1);
    let heartbeat = Arc::new(Heartbeat::new());
    heartbeat.set_stall_for_test(Duration::from_secs(2));
    let fatal = Arc::new(ChainModelFatal::new());
    spawn_watchdog(&heartbeat, fatal.clone()).unwrap();
    let _installed = install(heartbeat.clone());
    let _in_flight = heartbeat.command();
    let watched = heartbeat.clone();
    let watcher = std::thread::spawn(move || {
        let began = Instant::now();
        while fatal.reason().is_none() && began.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let at_firing = watched.beats();
        std::thread::sleep(Duration::from_millis(500));
        let seen = (fatal.reason(), at_firing, watched.beats());
        released.store(true, Ordering::SeqCst);
        seen
    });
    assert_eq!(v.validate_block(&block, &[], height, &roots, &nulls), Ok(()));
    let (reason, at_firing, later) = watcher.join().unwrap();
    assert!(reason.is_some_and(|r| r.contains("no progress")), "the watchdog fires while one worker hangs");
    // One beat for the command and one for each proof that finished. The other workers finish theirs, then nothing moves.
    assert_eq!((at_firing, later), (24, 24));
}
