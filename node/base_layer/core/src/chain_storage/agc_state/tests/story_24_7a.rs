// Copyright 2026. The AggoraCoin Project
//
// Story 24.7a, P7b (D-909, D-910; DW-2111): the three tests the end-of-story reads asked for, over the node's submission path and its pool and relay bounds.
//   cd node && cargo test --release -p tari_core --lib story_24_7a -- --test-threads=1
//
// - a junk proof under a bad fee costs no proof decode at the submission path (`submit_payment` decodes the statement, never the 512 B proof, until the validator's cheap
//   checks and the sender's budget agree);
// - the comparison of two payments for "the same payment, or a conflict" includes the flag and the trailer, in both shapes;
// - the relay's and the pool's bounds hold for both sizes of both shapes (751 / 1,551 B and 793 / 1,593 B).
use super::*;
use crate::{
    agc_service::{
        item_relay::{max_wire_bytes, KIND_PAYMENT, KIND_TWO_INPUT_PAYMENT},
        max_payments_per_block, same_payment_by_fields, AgcMempool, BanPolicy, Origin,
    },
    chain_storage::agc_selector::submit_payment,
    chain_storage::chain_model_driver::PaymentSubmitError,
    validation::payment::{
        AnyPayment, MempoolRejectReason, PaymentMempool, PaymentValidator, TwoInputPayment, PAIR_FIRST_WIRE_LEN, PAIR_TRAILER_LEN, PROOF_DECODES,
        PAIR_TWO_INPUT_FIRST_WIRE_LEN, PAIR_TWO_INPUT_WIRE_LEN, PAIR_WIRE_LEN,
    },
};

/// A trailer that is not all zero, and another that differs from it in one byte.
fn trailer(b: u8) -> Option<Box<[u8; PAIR_TRAILER_LEN]>> {
    let mut t = [7u8; PAIR_TRAILER_LEN];
    t[PAIR_TRAILER_LEN - 1] = b;
    Some(Box::new(t))
}

/// The one-input payment `n` with or without a trailer and a fee that covers either length (1,551 B at 894 an atomic unit a byte is 1,386,594).
fn one_of(n: u64, root: Field, with_trailer: bool, fee: u64) -> PaymentTransaction {
    let base = payment(n, root);
    PaymentTransaction { fee, carried: PairCarried { trailer: with_trailer.then(|| trailer(1)).flatten(), ..base.carried.clone() }, ..base }
}

/// The two-input payment `n`, as above (1,593 B at 894 is 1,424,142).
fn two_of(n: u64, root: Field, with_trailer: bool, fee: u64) -> TwoInputPayment {
    let base = two_input(n, root);
    TwoInputPayment { fee, carried: PairCarried { trailer: with_trailer.then(|| trailer(1)).flatten(), ..base.carried.clone() }, ..base }
}

const GOOD_FEE: u64 = 2_000_000;

fn started_with_standin() -> (AgcChainState<PaymentValidator>, Field) {
    let mut s = AgcChainState::open_with(NET, rules(), Box::new(MemAtomicStore::new()), PaymentValidator::standin(), randomx()).expect("open");
    s.apply_genesis().expect("genesis");
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    (s, root)
}

/// ⭐ **DW-2111 at the submission path.** `submit_payment` decodes the statement and keeps the proof as bytes: the validator decodes the proof only after the fee floor, the
/// epoch, the root window, the nullifier and the sender's budget have agreed. So a junk proof (0xFF throughout, which no codec accepts) under a fee below the floor, or a wrong
/// epoch, is refused for THAT reason and costs no proof decode; under a good statement it is refused as a proof the codec rejects, after exactly one decode. Both shapes, both lengths.
#[test]
fn story_24_7a_a_junk_proof_under_a_bad_fee_costs_no_proof_decode() {
    let (s, root) = started_with_standin();
    let epoch = phase1_math::epoch_at_height_in(s.tip_height().unwrap().unwrap() + 1, EPOCH_LEN);
    let bans = BanPolicy::new();
    let decodes = || PROOF_DECODES.with(|c| c.get());
    let junk = |mut wire: Vec<u8>| {
        let at = wire.len() - PROOF_LEN;
        wire[at..].fill(0xFF);
        wire
    };
    for (shape_two, with_trailer) in [(false, false), (false, true), (true, false), (true, true)] {
        let wire = |fee: u64, epoch: u32| -> Vec<u8> {
            junk(if shape_two {
                TwoInputPayment { epoch, ..two_of(1, root, with_trailer, fee) }.to_wire_bytes().expect("wire")
            } else {
                PaymentTransaction { epoch, ..one_of(1, root, with_trailer, fee) }.to_wire_bytes().expect("wire")
            })
        };
        let name = format!("{} input, trailer {with_trailer}", if shape_two { "two" } else { "one" });
        let mut pool = Ok(AgcMempool::new(PaymentValidator::standin()));
        let refused = |pool: &mut Result<AgcMempool<PaymentValidator>, String>, wire: &[u8], sender: u8| -> String {
            match submit_payment(pool, &s, shape_two, wire, vec![sender], &bans) {
                (Err(PaymentSubmitError::Refused(m)), false) => m,
                other => panic!("{name}: expected a refusal, got {other:?}"),
            }
        };
        // A fee below the floor: the first cheap check, no proof decode.
        let before = decodes();
        let m = refused(&mut pool, &wire(0, epoch), 1);
        assert!(m.starts_with("FeeBelowFloor"), "{name}: {m}");
        assert_eq!(decodes(), before, "{name}: the proof was decoded for a payment the fee floor refuses");
        // A wrong epoch under a good fee: still a cheap check.
        let m = refused(&mut pool, &wire(GOOD_FEE, epoch + 1), 1);
        assert!(m.starts_with("WrongEpoch"), "{name}: {m}");
        assert_eq!(decodes(), before, "{name}: the proof was decoded for a payment the epoch check refuses");
        // Control: every cheap check agrees, so the proof IS decoded (once) and the codec's refusal is named.
        let m = refused(&mut pool, &wire(GOOD_FEE, epoch), 1);
        assert!(m.starts_with("ProofDecodeRejected"), "{name}: {m}");
        assert_eq!(decodes(), before + 1, "{name}: the proof is decoded exactly once, after the cheap checks");
        // The wire's own checks still come first and still cost no proof decode: a reserved byte 0, a length that is not the shape's.
        let mut reserved = wire(GOOD_FEE, epoch);
        reserved[0] = 0x31;
        let (answer, held) = submit_payment(&mut pool, &s, shape_two, &reserved, vec![2], &bans);
        assert!(matches!(answer, Err(PaymentSubmitError::Refused(ref m)) if m.contains("reserved")) && !held, "{name}: {answer:?}");
        let (answer, _) = submit_payment(&mut pool, &s, shape_two, &wire(GOOD_FEE, epoch)[1..], vec![2], &bans);
        assert!(matches!(answer, Err(PaymentSubmitError::Refused(_))), "{name}: {answer:?}");
        assert_eq!(decodes(), before + 1, "{name}: a malformed statement costs no proof decode either");
    }
}

/// **The conflict comparison includes the flag and the trailer, in BOTH shapes** (the flag is `trailer.is_some()`): a proof variant is the same payment, and a payment of the
/// same notes that differs in its flag (a trailer added or dropped) or in one byte of its trailer is a CONFLICT, never the same payment. Through the pool: it is verified once and
/// held beside the pooled payment, not refused as a proof variant. (`story_16_22.rs` covers the one-input fields; this adds the trailer to the two-input shape.)
#[test]
fn story_24_7a_the_conflict_comparison_includes_the_flag_and_the_trailer() {
    let root = small(9);
    let (one, two) = (one_of(1, root, true, GOOD_FEE), two_of(1, root, true, GOOD_FEE));
    // Fields: the shapes' own, by `same_payment_by_fields`.
    for (name, base, variant, other_trailer, no_trailer, with_trailer_added) in [
        (
            "one input",
            AnyPayment::One(one.clone()),
            AnyPayment::One(PaymentTransaction { proof: proof_of(77), ..one.clone() }),
            AnyPayment::One(PaymentTransaction { carried: PairCarried { trailer: trailer(2), ..one.carried.clone() }, ..one.clone() }),
            AnyPayment::One(PaymentTransaction { carried: PairCarried { trailer: None, ..one.carried.clone() }, ..one.clone() }),
            AnyPayment::One(PaymentTransaction { carried: PairCarried { trailer: trailer(1), ..one.carried.clone() }, ..one_of(1, root, false, GOOD_FEE) }),
        ),
        (
            "two inputs",
            AnyPayment::Two(two.clone()),
            AnyPayment::Two(TwoInputPayment { proof: proof_of(77), ..two.clone() }),
            AnyPayment::Two(TwoInputPayment { carried: PairCarried { trailer: trailer(2), ..two.carried.clone() }, ..two.clone() }),
            AnyPayment::Two(TwoInputPayment { carried: PairCarried { trailer: None, ..two.carried.clone() }, ..two.clone() }),
            AnyPayment::Two(TwoInputPayment { carried: PairCarried { trailer: trailer(1), ..two.carried.clone() }, ..two_of(1, root, false, GOOD_FEE) }),
        ),
    ] {
        assert!(same_payment_by_fields(&base, &base), "{name}");
        assert!(same_payment_by_fields(&base, &variant), "{name}: a proof variant is the same payment");
        assert!(!same_payment_by_fields(&base, &other_trailer), "{name}: one trailer byte changed is a conflict");
        assert!(!same_payment_by_fields(&base, &no_trailer), "{name}: the flag dropped is a conflict");
        assert!(!same_payment_by_fields(&no_trailer, &base), "{name}: and the other way");
        assert!(same_payment_by_fields(&base, &with_trailer_added), "{name}: a flag-0 payment given the base's trailer is the base again");
    }

    // Through the pool, for each way a payment of the same notes can differ in the handshake: a fresh state and pool each time (the chain is deterministic, so the root is the same).
    for shape_two in [false, true] {
        let build = |root: Field, with_trailer: bool, t: u8, proof: u8| -> AnyPayment {
            let trailer = with_trailer.then(|| trailer(t)).flatten();
            if shape_two {
                let b = two_of(1, root, true, GOOD_FEE);
                AnyPayment::Two(TwoInputPayment { carried: PairCarried { trailer, ..b.carried.clone() }, proof: proof_of(proof), ..b })
            } else {
                let b = one_of(1, root, true, GOOD_FEE);
                AnyPayment::One(PaymentTransaction { carried: PairCarried { trailer, ..b.carried.clone() }, proof: proof_of(proof), ..b })
            }
        };
        let name = if shape_two { "two inputs" } else { "one input" };
        // The pooled payment: flag 1, trailer byte 1.
        for (what, conflicting, expect_held) in [("a proof variant", (true, 1, 9), false), ("one trailer byte changed", (true, 2, 3), true), ("the trailer dropped (flag 0)", (false, 1, 3), true)] {
            let mut s = started(ModelCheck::default());
            extend(&mut s, 3, 10);
            let root = root_now(&s);
            let mut pool = AgcMempool::new(ModelCheck::default());
            let origin = |n: u8| Origin::Peer(vec![n]);
            let out = pool.submit_or_hold_conflict(&origin(1), build(root, true, 1, 3), &s, 1_000);
            assert!(out.result.is_ok() && !out.held, "{name}, {what}: the pooled payment: {:?}", out.result);
            let (with_trailer, t, proof) = conflicting;
            let out = pool.submit_or_hold_conflict(&origin(2), build(root, with_trailer, t, proof), &s, 1_000);
            assert_eq!(out.held, expect_held, "{name}, {what}: {:?}", out.result);
            if expect_held {
                assert_eq!((pool.len(), pool.conflicts().len()), (1, 1), "{name}, {what}: held BESIDE the pool, never in it");
            } else {
                assert!(
                    matches!(out.result, Err(crate::agc_service::AgcMempoolError::Pool(MempoolRejectReason::NullifierConflict))),
                    "{name}, {what}: {:?}",
                    out.result
                );
                assert_eq!(pool.conflicts().len(), 0, "{name}, {what}");
            }
        }
    }
}

/// ⭐ **The relay's and the pool's bounds hold for both sizes of both shapes** (D-909: 751 and 1,551 B; 793 and 1,593 B). The relay: a kind names its shape, the kind's byte bound
/// holds the shape's larger length, and the bytes are decoded as THAT shape only (the other shape's two lengths are refused, whatever their flag). The pool: its byte limit charges each
/// payment its own wire size, so a pool sized for k payments of a length holds k and refuses the next at the same fee per byte. The block counts: a bound on a COUNT uses the smaller length
/// (751 B), a bound on BYTES the larger (the fetch budget counts each id at its list's larger length).
#[test]
fn story_24_7a_the_relay_and_pool_bounds_hold_for_two_sizes() {
    // The four sizes, from the constants.
    assert_eq!((PAIR_WIRE_LEN, PAIR_FIRST_WIRE_LEN, PAIR_TWO_INPUT_WIRE_LEN, PAIR_TWO_INPUT_FIRST_WIRE_LEN), (751, 1_551, 793, 1_593));

    // The relay's bounds: the two-input kind holds exactly its larger length; the one-input kind holds at least its larger length (the codec, not the kind's bound, refuses every other).
    assert_eq!(max_wire_bytes(KIND_TWO_INPUT_PAYMENT), Some(PAIR_TWO_INPUT_FIRST_WIRE_LEN));
    assert!(max_wire_bytes(KIND_PAYMENT).unwrap() >= PAIR_FIRST_WIRE_LEN);

    // The submission path, per kind: each shape admits its own two lengths and refuses the other shape's two, by length.
    let (s, root) = started_with_standin();
    let epoch = phase1_math::epoch_at_height_in(s.tip_height().unwrap().unwrap() + 1, EPOCH_LEN);
    let bans = BanPolicy::new();
    let one_wire = |with_trailer: bool, n: u64| PaymentTransaction { epoch, ..one_of(n, root, with_trailer, GOOD_FEE) }.sealed_standin().to_wire_bytes().expect("wire");
    let two_wire = |with_trailer: bool, n: u64| TwoInputPayment { epoch, ..two_of(n, root, with_trailer, GOOD_FEE) }.sealed_standin().to_wire_bytes().expect("wire");
    let mut pool = Ok(AgcMempool::new(PaymentValidator::standin()));
    for (n, (wire, two)) in [
        (one_wire(false, 1), false),
        (one_wire(true, 2), false),
        (two_wire(false, 3), true),
        (two_wire(true, 4), true),
    ]
    .into_iter()
    .enumerate()
    {
        let expect = [PAIR_WIRE_LEN, PAIR_FIRST_WIRE_LEN, PAIR_TWO_INPUT_WIRE_LEN, PAIR_TWO_INPUT_FIRST_WIRE_LEN][n];
        assert_eq!(wire.len(), expect, "payment {n}'s length");
        let kind_bound = max_wire_bytes(if two { KIND_TWO_INPUT_PAYMENT } else { KIND_PAYMENT }).unwrap();
        assert!(wire.len() <= kind_bound, "payment {n}: {} B is within its kind's bound of {kind_bound}", wire.len());
        let (answer, held) = submit_payment(&mut pool, &s, two, &wire, vec![n as u8], &bans);
        assert!(answer.is_ok() && !held, "payment {n} ({} B) is admitted by its own shape: {answer:?}", wire.len());
        let (answer, _) = submit_payment(&mut pool, &s, !two, &wire, vec![n as u8], &bans);
        assert!(matches!(answer, Err(PaymentSubmitError::Refused(_))), "payment {n} ({} B) is refused as the other shape: {answer:?}", wire.len());
    }
    assert_eq!(pool.as_ref().ok().map(|p| p.len()), Some(4), "the four admitted payments are pooled, and no other-shape reading added one");

    // The pool's byte limit charges each payment its OWN wire size.
    let samples: [(&str, Box<dyn Fn(u64) -> AnyPayment>, usize); 4] = [
        ("one input, flag 0", Box::new(move |n| AnyPayment::One(one_of(n, root, false, GOOD_FEE))), PAIR_WIRE_LEN),
        ("one input, flag 1", Box::new(move |n| AnyPayment::One(one_of(n, root, true, GOOD_FEE))), PAIR_FIRST_WIRE_LEN),
        ("two inputs, flag 0", Box::new(move |n| AnyPayment::Two(two_of(n, root, false, GOOD_FEE))), PAIR_TWO_INPUT_WIRE_LEN),
        ("two inputs, flag 1", Box::new(move |n| AnyPayment::Two(two_of(n, root, true, GOOD_FEE))), PAIR_TWO_INPUT_FIRST_WIRE_LEN),
    ];
    for (name, make, size) in samples {
        assert_eq!(make(0).wire_size() as usize, size, "{name}");
        let k = 3u128;
        let mut p = PaymentMempool::with_byte_limit(k * size as u128).with_network(NET);
        for n in 0..k as u64 {
            p.insert(make(n)).unwrap_or_else(|e| panic!("{name}: payment {n} of {k} fits: {e:?}"));
        }
        assert_eq!(p.len(), 3, "{name}");
        assert_eq!(p.insert(make(3)).unwrap_err(), MempoolRejectReason::MempoolFull, "{name}: the next one is over the byte limit and pays no more a byte");
        assert_eq!(p.len(), 3, "{name}: nothing was evicted for it");
    }

    // The counts: a bound on a COUNT uses the smaller length, a bound on BYTES the larger.
    assert_eq!(max_payments_per_block().unwrap(), usize::try_from(phase1_math::BLOCK_CEILING_BYTES).unwrap() / PAIR_WIRE_LEN);
    let budget = crate::agc_service::fetch_budget(2, 3, None).unwrap();
    assert_eq!(budget.max_payments, 5);
    assert_eq!(budget.max_bytes, 2 * PAIR_FIRST_WIRE_LEN as u128 + 3 * PAIR_TWO_INPUT_FIRST_WIRE_LEN as u128);
}

/// **A first payment pays the floor for its whole wire length**, the 800 B trailer included (the fee floor is 894 an atomic unit a byte on `wire.len()`): the fee that clears the
/// floor of a payment WITHOUT a trailer (751 B, 793 B) is refused as `FeeBelowFloor` on the same notes WITH one (1,551 B, 1,593 B), and the fee of exactly the longer floor is not.
#[test]
fn story_24_7a_a_first_payment_pays_the_floor_for_its_whole_length() {
    let (s, root) = started_with_standin();
    let bans = BanPolicy::new();
    let price = phase1_math::FEE_PRICE_PER_BYTE as u64;
    let junk = |mut wire: Vec<u8>| {
        let at = wire.len() - PROOF_LEN;
        wire[at..].fill(0xFF);
        wire
    };
    for (shape_two, short, long) in [(false, PAIR_WIRE_LEN, PAIR_FIRST_WIRE_LEN), (true, PAIR_TWO_INPUT_WIRE_LEN, PAIR_TWO_INPUT_FIRST_WIRE_LEN)] {
        let wire = |fee: u64, with_trailer: bool| -> Vec<u8> {
            junk(if shape_two {
                two_of(1, root, with_trailer, fee).to_wire_bytes().expect("wire")
            } else {
                one_of(1, root, with_trailer, fee).to_wire_bytes().expect("wire")
            })
        };
        let judged = |fee: u64, with_trailer: bool| -> String {
            let w = wire(fee, with_trailer);
            assert_eq!(w.len(), if with_trailer { long } else { short });
            let mut pool = Ok(AgcMempool::new(PaymentValidator::standin()));
            match submit_payment(&mut pool, &s, shape_two, &w, vec![1], &bans) {
                (Err(PaymentSubmitError::Refused(m)), _) => m,
                other => panic!("expected a refusal (the proof is junk), got {other:?}"),
            }
        };
        let (short_floor, long_floor) = (price * short as u64, price * long as u64);
        // Without a trailer, the short floor clears the fee check (the junk proof is what is refused); one unit less does not.
        assert!(judged(short_floor, false).starts_with("ProofDecodeRejected"), "shape two={shape_two}");
        assert!(judged(short_floor - 1, false).starts_with("FeeBelowFloor"));
        // With a trailer the SAME fee is below the floor; the longer floor clears it, one unit less does not.
        assert!(judged(short_floor, true).starts_with("FeeBelowFloor"), "shape two={shape_two}: the trailer's bytes are paid for");
        assert!(judged(long_floor - 1, true).starts_with("FeeBelowFloor"));
        assert!(judged(long_floor, true).starts_with("ProofDecodeRejected"), "shape two={shape_two}");
    }
}
