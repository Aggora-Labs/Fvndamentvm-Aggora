// Story 2.6: one test per I/O-matrix row (the spec's own task: "tests -- one per matrix row"), plus the
// DoS-ordering acceptance criterion. ⭐ Story 14.8: the verifier is PLONK, in process, under the pinned key; the cheap-reject rows run through the
// REAL validator (`PaymentValidator::new()`), and the tests that need a payment the real verifier accepts are in `tests/story_14_8.rs`, which
// takes REAL payments from the committed corpus (the node's tests cannot prove: no Go, no `agc_prover` in `node/`).
use super::*;
use sha2::{Digest, Sha256};
use crate::chain_storage::{nullifiers::NullifierSet, roots::RootWindow};

fn nf(n: u8) -> Field {
    let mut f = [0u8; 32];
    f[31] = n;
    f
}

/// A transaction shaped so every cheap check passes: valid lengths, a fee far above any floor, epoch 0
/// (height 0's epoch), city 0 (on the roster), and an empty proof (only reached once every cheap check has
/// already passed, which none of the individual-check tests below let it do — they each break exactly one
/// field and confirm exactly one `RejectReason`).
fn base_tx() -> PaymentTransaction {
    PaymentTransaction {
        root: [0u8; 32],
        epoch: 0,
        city: 0,
        fee: u64::MAX,
        owed: 0,
        nullifier: nf(1),
        out0: [1u8; 32],
        out1: [2u8; 32],
        carried: PairCarried { ct0: [0u8; CT_LEN], tag0: [0u8; PAIR_TAG_LEN], ct1: [0u8; CT_LEN], tag1: [0u8; PAIR_TAG_LEN], trailer: None },
        proof: Vec::new(),
    }
}

/// A validator for the genesis vk (`GENESIS_VK`, DW-65): these cheap-reject tests never hand it to the real
/// verifier, since they all fail before step 10, but it is the same validator a real node builds.
fn validator() -> PaymentValidator {
    PaymentValidator::new().expect("the real validator: the pinned key, in process")
}

// ---- D-53: `validate`'s own internal order, by what each step reads -----------------------------------------

/// A [`KvStore`] over memory that counts its reads.
struct CountingKv {
    inner: crate::chain_storage::kv::MemKvStore,
    reads: std::rc::Rc<std::cell::Cell<u64>>,
}

impl crate::chain_storage::kv::KvStore for CountingKv {
    fn seek_prefix(&self, _prefix: &[u8], _from: &[u8]) -> Result<Option<(Vec<u8>, Vec<u8>)>, crate::chain_storage::kv::StoreError> {
        Err(crate::chain_storage::kv::StoreError::Backend("this store cannot seek by prefix (only the award table's backends need it)".into()))
    }

    fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, crate::chain_storage::kv::StoreError> {
        self.reads.set(self.reads.get() + 1);
        self.inner.get(key)
    }

    fn put(&mut self, key: &[u8], value: &[u8]) -> Result<(), crate::chain_storage::kv::StoreError> {
        self.inner.put(key, value)
    }

    fn delete(&mut self, key: &[u8]) -> Result<(), crate::chain_storage::kv::StoreError> {
        self.inner.delete(key)
    }
}

/// **`validate`'s internal order, where the 100x used to live** (D-53: the root window at step 7, the proof at step 12).
/// Each later step is shown not to have run when an earlier one decides, by what it would have read or produced:
///
/// - a root outside the window, a spent nullifier **and** a garbage proof: refused for the root (step 7), with exactly one
///   read of the root window (its index) and **none** of the nullifier set (step 8);
/// - a root in the window, the nullifier spent, a garbage proof: refused for the nullifier (step 8), not for the proof's
///   decode (step 9), which has not run;
/// - both fine, a garbage proof: only now is the proof looked at (step 9), the verifier (step 12) never reached.
#[test]
fn agc_state_validate_runs_the_root_window_before_the_nullifier_set_before_the_proof() {
    let (root_reads, null_reads) = (std::rc::Rc::new(std::cell::Cell::new(0u64)), std::rc::Rc::new(std::cell::Cell::new(0u64)));
    let mut roots = RootWindow::from_store(Box::new(CountingKv {
        inner: crate::chain_storage::kv::MemKvStore::new(),
        reads: root_reads.clone(),
    }))
    .unwrap();
    let mut nulls = NullifierSet::from_stores(
        Box::new(CountingKv { inner: crate::chain_storage::kv::MemKvStore::new(), reads: null_reads.clone() }),
        Box::new(crate::chain_storage::kv::MemKvStore::new()),
    )
    .unwrap();
    roots.push(0, [7u8; 32]).unwrap();
    nulls.begin_block(0).unwrap();
    nulls.insert_if_absent(nf(1)).unwrap();
    nulls.commit_block().unwrap();
    let mut v = validator();

    let mut tx = base_tx();
    tx.epoch = phase1_math::epoch_at_height(1);
    tx.nullifier = nf(1); // spent
    tx.proof = vec![0xAB; 50]; // garbage

    // Root outside the window (the window holds only [7; 32]).
    tx.root = [9u8; 32];
    let (r0, n0) = (root_reads.get(), null_reads.get());
    assert_eq!(v.validate(&tx, 1, &roots, &nulls), Err(RejectReason::RootNotInWindow));
    assert_eq!(root_reads.get() - r0, 1, "one read of the root window: its index, not a scan");
    assert_eq!(null_reads.get() - n0, 0, "the nullifier set was not consulted: the root decided");

    // Root in the window, nullifier spent.
    tx.root = [7u8; 32];
    let (r0, n0) = (root_reads.get(), null_reads.get());
    assert_eq!(v.validate(&tx, 1, &roots, &nulls), Err(RejectReason::NullifierAlreadySpent));
    assert_eq!((root_reads.get() - r0, null_reads.get() - n0), (1, 1));

    // Both fine: the garbage proof is looked at for the first time.
    tx.nullifier = nf(2);
    assert!(matches!(v.validate(&tx, 1, &roots, &nulls), Err(RejectReason::ProofDecodeRejected(_))));
}

// ---- the matrix's cheap rows, each isolating exactly one field ------------------------------------------

/// Story 24.7a: a ciphertext, a tag or a trailer of a message (proto) of the wrong length is refused BY NAME (`WireError::BadLength`, with the field and both lengths),
/// before anything is hashed; the right lengths (a trailer empty or exactly 800 B) pass the length checks (the empty test proof then fails the codec, which is
/// not a length error). This replaces the old `BadCiphertextLength` / `BadTagLength` of the validator: the validator now holds fixed-size arrays and cannot be
/// handed a wrong length; the boundary that can is the message conversion.
#[test]
fn valid_lengths_pass_wrong_ones_are_rejected_by_name() {
    let (ct, tag, root) = ([0u8; CT_LEN], [0u8; PAIR_TAG_LEN], [0u8; 32]);
    let parts = |ct0: &[u8], tag0: &[u8], ct1: &[u8], tag1: &[u8], trailer: &[u8]| {
        PaymentTransaction::from_message_parts(
            MessageParts {
                root: &root,
                epoch: 0,
                city: 0,
                fee: 0,
                owed: 0,
                nullifier: &root,
                out0: &root,
                out1: &root,
                ct0,
                tag0,
                ct1,
                tag1,
                trailer,
            },
            vec![0u8; PROOF_LEN],
        )
    };
    assert_eq!(parts(&ct[..CT_LEN - 1], &tag, &ct, &tag, &[]).unwrap_err(), WireError::BadLength { field: "ct0", expected: CT_LEN, found: CT_LEN - 1 });
    assert_eq!(parts(&ct, &[0u8; PAIR_TAG_LEN + 1], &ct, &tag, &[]).unwrap_err(), WireError::BadLength { field: "tag0", expected: PAIR_TAG_LEN, found: PAIR_TAG_LEN + 1 });
    assert_eq!(parts(&ct, &tag, &[], &tag, &[]).unwrap_err(), WireError::BadLength { field: "ct1", expected: CT_LEN, found: 0 });
    assert_eq!(parts(&ct, &tag, &ct, &[], &[]).unwrap_err(), WireError::BadLength { field: "tag1", expected: PAIR_TAG_LEN, found: 0 });
    // The trailer: empty or exactly 800 B, nothing between (a flag-1 payment with a short trailer is not a payment).
    assert_eq!(
        parts(&ct, &tag, &ct, &tag, &[0u8; PAIR_TRAILER_LEN - 1]).unwrap_err(),
        WireError::BadLength { field: "trailer", expected: PAIR_TRAILER_LEN, found: PAIR_TRAILER_LEN - 1 }
    );
    assert_eq!(
        parts(&ct, &tag, &ct, &tag, &[0u8; PAIR_TRAILER_LEN + 1]).unwrap_err(),
        WireError::BadLength { field: "trailer", expected: PAIR_TRAILER_LEN, found: PAIR_TRAILER_LEN + 1 }
    );
    // A root of the wrong length is a named length error too.
    assert!(matches!(
        PaymentTransaction::from_message_parts(
            MessageParts { root: &root[..31], epoch: 0, city: 0, fee: 0, owed: 0, nullifier: &root, out0: &root, out1: &root, ct0: &ct, tag0: &tag, ct1: &ct, tag1: &tag, trailer: &[] },
            vec![0u8; PROOF_LEN]
        ),
        Err(WireError::BadLength { field: "root", expected: 32, found: 31 })
    ));
}

#[test]
fn low_fee_is_rejected_even_when_every_other_field_is_also_wrong() {
    let mut v = validator();
    let roots = RootWindow::in_memory();
    let nulls = NullifierSet::in_memory();
    let mut tx = base_tx();
    tx.fee = 0; // far below the floor
    tx.epoch = 999; // ALSO wrong, to prove the fee check runs first (D-25 §Spec-Change-Log: never a junk filter, but a real, first, hard rule)
    tx.city = 50_000; // ALSO out of range
    let required = phase1_math::FEE_PRICE_PER_BYTE * u128::from(tx.wire_size());
    assert_eq!(
        v.validate(&tx, 0, &roots, &nulls),
        Err(RejectReason::FeeBelowFloor { fee: 0, wire_size: tx.wire_size(), required })
    );
}

/// The fee-floor comparison is strict (`<`): a fee exactly at the floor must pass this check (an
/// accidental `<=` would reject a legitimately-priced payment, and only `fee = 0` was tested before).
#[test]
fn fee_exactly_at_the_floor_passes_the_fee_check() {
    let mut v = validator();
    let roots = RootWindow::in_memory();
    let nulls = NullifierSet::in_memory();
    let mut tx = base_tx();
    let required = phase1_math::FEE_PRICE_PER_BYTE * u128::from(tx.wire_size());
    tx.fee = u64::try_from(required).expect("required fee fits in u64 for this wire size");
    // Still rejected later (empty proof, empty root window) -- what matters is that it is
    // never `FeeBelowFloor`, proving the check let a fee exactly at the floor through.
    match v.validate(&tx, 0, &roots, &nulls) {
        Err(RejectReason::FeeBelowFloor { .. }) => panic!("a fee exactly at the floor must not be rejected as below it"),
        _ => {},
    }
}

// Story 24.7a P4: removed, the age is gone. `an_age_far_past_the_frozen_k_table_does_not_panic_and_is_clamped` and `an_age_wider_than_its_wire_charge_is_rejected`
// tested the age's k lookup and its 2-byte wire width: a payment carries no age and the node no `k` on the payment path (the circuit proves `owed`). Their
// successor for a width that DOES remain, the city's 2 bytes, is the next test (DW-2106).

/// **DW-2106: a city wider than its 2 wire bytes is refused by name, never narrowed with `as`.** A city of a message (a `u32`) reaches a payment only through
/// `city_to_wire` (and so `from_message_parts`); 65,535 (the widest) passes, 65,536 (the circuit's `CITY_ID_BOUND`) and above are `FieldTooWide`.
#[test]
fn a_city_wider_than_its_wire_width_is_refused_by_name_never_narrowed() {
    assert_eq!(city_to_wire("city", u32::from(u16::MAX)), Ok(u16::MAX));
    for city in [u32::from(u16::MAX) + 1, phase1_math::CITY_ID_BOUND, phase1_math::CITY_ID_BOUND + 1, u32::MAX] {
        assert_eq!(city_to_wire("city", city), Err(WireError::FieldTooWide { field: "city", value: u64::from(city), bytes: 2 }), "city {city}");
    }
    // Through the message conversion: 65,536 would narrow to 0 (a live city) if it were cast.
    let z = [0u8; 32];
    let parts = |city: u32| MessageParts {
        root: &z,
        epoch: 0,
        city,
        fee: 0,
        owed: 0,
        nullifier: &z,
        out0: &z,
        out1: &z,
        ct0: &[0u8; CT_LEN],
        tag0: &[0u8; PAIR_TAG_LEN],
        ct1: &[0u8; CT_LEN],
        tag1: &[0u8; PAIR_TAG_LEN],
        trailer: &[],
    };
    assert_eq!(
        PaymentTransaction::from_message_parts(parts(65_536), vec![0u8; PROOF_LEN]).unwrap_err(),
        WireError::FieldTooWide { field: "city", value: 65_536, bytes: 2 }
    );
}

#[test]
fn wrong_epoch_is_rejected() {
    let mut v = validator();
    let roots = RootWindow::in_memory();
    let nulls = NullifierSet::in_memory();
    let mut tx = base_tx();
    tx.epoch = 5; // height 0's epoch is 0
    assert_eq!(v.validate(&tx, 0, &roots, &nulls), Err(RejectReason::WrongEpoch { claimed: 5, expected: 0 }));

    // The boundary the other way: a claimed epoch that matches the height must pass this particular check
    // (root-window absence then decides it instead, never WrongEpoch).
    let mut tx2 = base_tx();
    tx2.epoch = 1;
    assert_eq!(v.validate(&tx2, phase1_math::BLOCKS_PER_EPOCH, &roots, &nulls), Err(RejectReason::RootNotInWindow));
}

#[test]
fn every_wire_city_passes_the_validators_own_checks_the_roster_is_the_states() {
    let mut v = validator();
    let roots = RootWindow::in_memory();
    let nulls = NullifierSet::in_memory();
    // Story 10.4 / Story 24.7a: a payment's city is a `u16` (the circuit's `CITY_ID_BOUND` is exactly its width), so the validator has no city bound left to check; whether
    // an id is a live city is the state's check (`AgcChainState::check_payment_city`: genesis, added, admitted), which has the decisions; the validator has none. Every
    // id passes the validator's cheap half (and fails later, at the root window here), the genesis roster's size included: an id past 28,414 may be an added city.
    for city in [0u16, (ROSTER_SIZE - 1) as u16, ROSTER_SIZE as u16, (ROSTER_SIZE + 1) as u16, 40_000, u16::MAX] {
        let mut tx = base_tx();
        tx.city = city;
        assert_eq!(v.validate(&tx, 0, &roots, &nulls), Err(RejectReason::RootNotInWindow), "city {city}");
    }
}

#[test]
fn root_not_in_the_window_is_rejected() {
    let mut v = validator();
    let roots = RootWindow::in_memory(); // nothing pushed: every root is "not in the window"
    let nulls = NullifierSet::in_memory();
    let tx = base_tx();
    assert_eq!(v.validate(&tx, 0, &roots, &nulls), Err(RejectReason::RootNotInWindow));
}

/// Follow-up review finding: `validate` did not check that `height` agrees with the tip `roots`/`nullifiers`
/// are actually at, so the epoch check (using `height` directly) and the root/nullifier lookups (using their
/// own internal tip) could silently disagree about which height was being validated. Exercises the frozen
/// root window (D-18; `ROOT_WINDOW_LEN`: 100 blocks at 120 s, 200 at Story 1.25's 60 s) through `validate` itself, not just `roots.rs`'s own
/// unit test, with `height` kept honestly at `tip + 1` throughout: a root last current `ROOT_WINDOW_LEN` blocks back is still accepted, one last
/// current one block further back is refused, and a `height` that disagrees with the tip is refused before either
/// root is even looked up.
#[test]
fn height_must_agree_with_the_root_windows_tip_and_the_root_window_boundary_holds_through_validate() {
    let window = crate::chain_storage::roots::ROOT_WINDOW_LEN;
    let mut v = validator();
    let mut roots = RootWindow::in_memory();
    let nulls = NullifierSet::in_memory();

    // A distinct root every height, 1..=window + 1, so each is current at exactly one height.
    let root_at = |h: u64| {
        let mut f = [0u8; 32];
        f[24..].copy_from_slice(&h.to_be_bytes());
        f
    };
    for h in 1..=window + 1 {
        roots.push(h, root_at(h)).unwrap();
    }
    let tip = roots.tip_height().unwrap(); // window + 1
    let height = tip + 1; // window + 2: the height a candidate block/mempool entry is validated for

    // Accepted: root_at(2) was last current at height 2, exactly `window` blocks back from the tip (window + 1).
    let mut tx = base_tx();
    tx.root = root_at(2);
    tx.epoch = phase1_math::epoch_at_height(height);
    match v.validate(&tx, height, &roots, &nulls) {
        Err(RejectReason::ProofDecodeRejected(_)) => {}, // still fails later (empty proof); the root check let it through
        other => panic!("a root exactly {window} blocks back must pass the root-window check, got {other:?}"),
    }

    // Rejected: root_at(1) was last current at height 1, `window` + 1 blocks back from the tip -- one past the window.
    let mut tx2 = base_tx();
    tx2.root = root_at(1);
    tx2.epoch = phase1_math::epoch_at_height(height);
    assert_eq!(v.validate(&tx2, height, &roots, &nulls), Err(RejectReason::RootNotInWindow));

    // The height-consistency check itself: a height disagreeing with the root window's tip is refused before
    // either root above is even looked up.
    match v.validate(&tx, height + 1, &roots, &nulls) {
        Err(RejectReason::Internal(_)) => {},
        other => panic!("a height inconsistent with the root window's tip must be refused, got {other:?}"),
    }
}

/// `check_height_consistency`'s nullifier-tip branch on its own (review finding: only the root-window branch
/// had a test, so deleting the nullifier check broke nothing). An empty root window constrains nothing; the
/// nullifier set's tip alone must refuse an inconsistent height.
#[test]
fn height_must_agree_with_the_nullifier_sets_tip() {
    let mut v = validator();
    let roots = RootWindow::in_memory();
    let mut nulls = NullifierSet::in_memory();
    for h in 0..=5u64 {
        nulls.begin_block(h).unwrap();
        nulls.commit_block().unwrap();
    }
    let mut tx = base_tx();
    tx.epoch = phase1_math::epoch_at_height(2);
    match v.validate(&tx, 2, &roots, &nulls) {
        Err(RejectReason::Internal(msg)) => assert!(msg.contains("nullifier set's tip"), "wrong guard fired: {msg}"),
        other => panic!("a height inconsistent with the nullifier set's tip must be refused, got {other:?}"),
    }
    let mut pool = PaymentMempool::new();
    match pool.revalidate(2, phase1_math::BLOCKS_PER_EPOCH, &roots, &nulls) {
        Err(RejectReason::Internal(msg)) => assert!(msg.contains("nullifier set's tip"), "wrong guard fired: {msg}"),
        other => panic!("revalidate must refuse the same inconsistent height, got {other:?}"),
    }
    // The consistent height gets past the guard (and fails later, on the empty root window).
    tx.epoch = phase1_math::epoch_at_height(6);
    assert_eq!(v.validate(&tx, 6, &roots, &nulls), Err(RejectReason::RootNotInWindow));
}

/// Story 8.7a (D-89 §2): the N-2 check and the pool's staleness check divide by the NETWORK's epoch length, never the model's
/// mainnet constant. At a 10-block epoch height 25 is in epoch 2; a payment claiming mainnet's epoch 0 is `WrongEpoch`, and one
/// claiming 2 gets past the epoch check (and fails later, on the empty root window). The default is mainnet's, byte-identical.
#[test]
fn the_epoch_check_divides_by_the_networks_epoch_length() {
    let roots = RootWindow::in_memory();
    let nulls = NullifierSet::in_memory();
    let mut tx = base_tx();
    let mut v = validator();
    // Default: mainnet's 43,200 (21,600 at 120 s, before Story 1.25), so height 25 is epoch 0.
    tx.epoch = 0;
    assert_eq!(v.validate(&tx, 25, &roots, &nulls), Err(RejectReason::RootNotInWindow));
    v.set_blocks_per_epoch(10);
    assert_eq!(v.validate(&tx, 25, &roots, &nulls), Err(RejectReason::WrongEpoch { claimed: 0, expected: 2 }));
    tx.epoch = 2;
    assert_eq!(v.validate(&tx, 25, &roots, &nulls), Err(RejectReason::RootNotInWindow));
    // The model's helper agrees with the plain division at both lengths.
    let epoch = phase1_math::BLOCKS_PER_EPOCH; // the heights straddle mainnet's boundaries, whatever its length
    for h in [0u64, 1, 9, 10, 25, epoch - 1, epoch, 2 * epoch] {
        assert_eq!(phase1_math::epoch_at_height(h), phase1_math::epoch_at_height_in(h, phase1_math::BLOCKS_PER_EPOCH));
        assert_eq!(u64::from(phase1_math::epoch_at_height_in(h, 10)), h / 10);
    }
}

#[test]
fn an_already_spent_nullifier_is_rejected() {
    let mut v = validator();
    let mut roots = RootWindow::in_memory();
    let mut nulls = NullifierSet::in_memory();
    let mut tx = base_tx();
    roots.push(0, tx.root).unwrap();
    nulls.begin_block(0).unwrap();
    nulls.insert_if_absent(tx.nullifier).unwrap();
    nulls.commit_block().unwrap();
    tx.epoch = phase1_math::epoch_at_height(1);
    assert_eq!(v.validate(&tx, 1, &roots, &nulls), Err(RejectReason::NullifierAlreadySpent));
}

/// The story's own DoS-ordering task: an invalid transaction must be rejected before a full proof
/// verification where a cheaper check already decides it. A wrong epoch and a garbage, wrong-length
/// "compressed proof" both hold at once; if decode (let alone verification) had run first, this would fail
/// with a decode error, not `WrongEpoch`.
#[test]
fn cheap_checks_reject_before_the_proof_is_even_decoded() {
    let mut v = validator();
    let roots = RootWindow::in_memory();
    let nulls = NullifierSet::in_memory();
    let mut tx = base_tx();
    tx.epoch = 12_345; // wrong for height 0
    tx.proof = vec![0xFFu8; 3]; // nowhere near 512 bytes; would error if decoded
    assert_eq!(v.validate(&tx, 0, &roots, &nulls), Err(RejectReason::WrongEpoch { claimed: 12_345, expected: 0 }));
}

#[test]
fn a_malformed_proof_reaches_decode_once_every_cheaper_check_agrees_and_is_rejected_by_name() {
    let mut v = validator();
    let mut roots = RootWindow::in_memory();
    let nulls = NullifierSet::in_memory();
    let mut tx = base_tx();
    roots.push(0, tx.root).unwrap();
    tx.epoch = phase1_math::epoch_at_height(1);
    tx.proof = vec![0u8; 7]; // every cheap check agrees; only the decode step can catch this
    match v.validate(&tx, 1, &roots, &nulls) {
        Err(RejectReason::ProofDecodeRejected(agc_plonk_verifier::Error::ProofLength { got: 7 })) => {},
        other => panic!("expected a decode-length rejection, got {other:?}"),
    }
}

#[test]
fn the_short_id_is_exactly_the_nullifier() {
    let tx = base_tx();
    assert_eq!(tx.short_id(), tx.nullifier);
}

/// The wire constants are D-909's, written out so a drift in any of them fails here: a ciphertext is 40 B, a view tag 4 B, the trailer 800 B (a 32 B ephemeral key and a 768 B
/// ML-KEM ciphertext), the proof 512 B, a payment 751 B (1,551 B with a trailer).
#[test]
fn the_wire_constants_are_d909s() {
    assert_eq!((CT_LEN, PAIR_TAG_LEN, PAIR_TRAILER_LEN, PROOF_LEN), (40, 4, 800, 512));
    assert_eq!((PAIR_STATEMENT_LEN, PAIR_WIRE_LEN, PAIR_FIRST_WIRE_LEN), (239, 751, 1_551));
    assert_eq!((PAIR_TWO_INPUT_STATEMENT_LEN, PAIR_TWO_INPUT_WIRE_LEN, PAIR_TWO_INPUT_FIRST_WIRE_LEN), (281, 793, 1_593));
    assert_eq!(MAX_PAYMENT_WIRE_LEN, 1_593);
    assert_eq!((PAIR_PUBLIC_INPUTS, PAIR_TWO_INPUT_PUBLIC_INPUTS), (10, 13));
    // ROSTER_SIZE is the live roster, not the circuit bound (D-211): it must fit under the circuit's CITY_ID_BOUND.
    assert!(u64::from(ROSTER_SIZE) <= u64::from(phase1_math::CITY_ID_BOUND), "the live roster has outgrown the circuit's CITY_ID_BOUND");
    // The fee floor prices exactly the 751 B payment at 894 an atomic unit a byte: 671,394 (and 1,386,594 with a trailer).
    let mut tx = base_tx();
    tx.proof = vec![0; PROOF_LEN];
    assert_eq!(tx.wire_size(), 751);
    assert_eq!(phase1_math::FEE_PRICE_PER_BYTE * u128::from(tx.wire_size()), 671_394);
    tx.carried.trailer = Some(Box::new([0u8; PAIR_TRAILER_LEN]));
    assert_eq!(tx.wire_size(), 1_551);
    assert_eq!(phase1_math::FEE_PRICE_PER_BYTE * u128::from(tx.wire_size()), 1_386_594);
}

// DW-2111's test of the cheap checks' order (no trailer hash before them) is `story_24_7a_the_cheap_checks_refuse_before_the_proof_decode_and_the_trailer_hash`
// in `tests/story_24_7a.rs`.

// ---- D-6: the k table is no longer loaded by the payment path (Story 24.7a) ----------------------------------------------

// Story 24.7a P4: removed, `load_k_table` and `check_k_table_bytes` (a flipped byte, a wrong length) are gone with the payment path's own table; the pin they guarded is the
// manifest's `K_TABLE_SHA256`, which the helper asserts and the next test reads against the canonical file.

/// Story 24.7a: the frozen `k` table is a TEST helper beside the payment path (`validation::k_table_for_test`), which checks the embedded bytes against the
/// genesis manifest's sha256 (D-6) and loads them; `PaymentValidator` holds no table.
#[test]
fn the_k_table_helper_loads_the_frozen_table_and_the_payment_validator_holds_none() {
    let k = crate::validation::k_table_for_test();
    assert!(k.k(0) > 0, "the table loaded");
    // The validator is built with no table: it has no `k` field to read (this is the compile-time half; the guard test reads the source).
    assert!(validator().is_real());
}

/// The genesis manifest's `K_TABLE_SHA256` is hand-copied from `reference/phase1-math/k_table.bin.sha256` and nothing else cross-checked the two, so they could
/// silently drift if the canonical file were ever regenerated and only one copy updated. Reads the canonical file at test time, anchored at `CARGO_MANIFEST_DIR`,
/// and asserts the constant matches it verbatim.
#[test]
fn k_table_sha256_constant_matches_the_canonical_file() {
    let canonical = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../reference/phase1-math/k_table.bin.sha256"
    ))
    .expect("reference/phase1-math/k_table.bin.sha256 must exist");
    let hash = canonical
        .split_whitespace()
        .next()
        .expect("a sha256sum-format file has the hash as its first whitespace-separated field");
    let pinned = crate::blocks::genesis_manifest::K_TABLE_SHA256;
    assert!(
        hash.eq_ignore_ascii_case(pinned),
        "K_TABLE_SHA256 (blocks/genesis_manifest.rs) has drifted from reference/phase1-math/k_table.bin.sha256: file says {hash}, constant says {pinned}"
    );
}

/// D-6 at the call site, not just at `load_k_table`: `KTable::frozen()` computes the same numbers as
/// `k_table.bin`, so a constructor that went back to rebuilding the table in-process would pass every
/// behavioural test here, including the load tests above (they call `load_k_table` directly). The only
/// discriminating check is that no code in this crate calls a rebuild method at all. Comment lines are
/// skipped (the docs name `frozen()` to say it is forbidden); the needles are split so this test does not
/// find itself.
#[test]
fn no_code_in_this_crate_rebuilds_the_k_table_in_process() {
    let forbidden = [concat!("KTable::", "frozen"), concat!("KTable::", "build")];
    let mut stack = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))];
    let mut offenders = Vec::new();
    let mut files_scanned = 0usize;
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read src dir") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                files_scanned += 1;
                let text = std::fs::read_to_string(&path).expect("read source file");
                for (n, line) in text.lines().enumerate() {
                    if line.trim_start().starts_with("//") {
                        continue;
                    }
                    if forbidden.iter().any(|f| line.contains(f)) {
                        offenders.push(format!("{}:{}", path.display(), n + 1));
                    }
                }
            }
        }
    }
    assert!(files_scanned > 100, "the scan must actually have walked tari_core's sources ({files_scanned} files)");
    assert!(
        offenders.is_empty(),
        "D-6: the k table is loaded from the embedded, sha256-checked k_table.bin, never rebuilt: {offenders:?}"
    );
}

// ---- DW-813: the embedded verification key, pinned by its fingerprint ---------------------------------------

#[test]
fn the_embedded_vk_is_the_pinned_one_and_a_validator_builds_on_it() {
    let vk = check_vk(Shape::OneInput, GENESIS_VK, GENESIS_VK_SHA256).expect("the committed key is the pinned one");
    assert_eq!(hex::encode(vk.fingerprint()), GENESIS_VK_SHA256);
    assert_eq!(GENESIS_VK.len(), 34_344, "gnark v0.16.4's vk of the one-input circuit");
    let v = PaymentValidator::new().expect("the validator builds on the genesis vk");
    assert!(v.is_real(), "`PaymentValidator::new()` builds the REAL verifier, never the stand-in");
}

/// **DW-813: the start-up check refuses a node whose compiled-in key does not match the pinned fingerprint, before any payment is read.** The
/// embedded bytes are `'static`, so the test drives the one check with a wrong pin and with corrupted copies; each is refused by name.
#[test]
fn a_wrong_fingerprint_or_a_flipped_key_byte_is_refused_before_any_payment_is_read() {
    let wrong_pin = "00".repeat(32);
    let e = check_vk(Shape::OneInput, GENESIS_VK, &wrong_pin).err().expect("a wrong pin is refused");
    assert!(e.contains("pinned fingerprint") && e.contains(GENESIS_VK_SHA256), "{e}");
    // A key one bit off is either not a key at all (refused by the parser, by name) or a different key (refused by the pin).
    for at in [0usize, 7, 31, 32, 100, 1_000, 5_000, 34_000, GENESIS_VK.len() - 1] {
        let mut corrupted = GENESIS_VK.to_vec();
        corrupted[at] ^= 0x01;
        assert!(check_vk(Shape::OneInput, &corrupted, GENESIS_VK_SHA256).is_err(), "byte {at}");
    }
    assert!(check_vk(Shape::OneInput, &GENESIS_VK[..GENESIS_VK.len() - 1], GENESIS_VK_SHA256).is_err(), "a truncated key");
    let mut longer = GENESIS_VK.to_vec();
    longer.push(0);
    assert!(check_vk(Shape::OneInput, &longer, GENESIS_VK_SHA256).is_err(), "a key with a trailing byte");
    // The TWO-input key is a well-formed key of another circuit: refused (by the shape's public-input count or by the pin), never accepted as this node's.
    let two = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../plonk-verifier/corpus2/vk2.bin")).expect("the two-input key of the committed corpus");
    assert!(check_vk(Shape::OneInput, &two, GENESIS_VK_SHA256).is_err(), "another circuit's key is refused by name");
    // The toy key of the corpus likewise.
    let toy = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../plonk-verifier/corpus/vk_toy.bin")).expect("the toy key of the committed corpus");
    assert!(check_vk(Shape::OneInput, &toy, GENESIS_VK_SHA256).is_err(), "a toy key is refused");
}

/// The pin is one number in four places (the compiled-in literal, the committed `.sha256`, `toolchain/pins.env`'s `PLONK_VK_SHA256` and the genesis
/// manifest's `artifact.verification_key.sha256`, which `genesis_manifest` renders from the literal); a drift in any of them fails here.
#[test]
fn the_vk_pin_is_the_committed_file_and_toolchain_pins() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
    let file = std::fs::read_to_string(format!("{root}/circuits/plonk/vk/agc_payment.vk.sha256")).expect("the .sha256 file");
    assert_eq!(file.split_whitespace().next(), Some(GENESIS_VK_SHA256), "circuits/plonk/vk/agc_payment.vk.sha256");
    let pins = std::fs::read_to_string(format!("{root}/toolchain/pins.env")).expect("pins.env");
    let pin = pins.lines().find_map(|l| l.strip_prefix("PLONK_VK_SHA256=")).expect("PLONK_VK_SHA256 in toolchain/pins.env");
    assert_eq!(pin.trim(), GENESIS_VK_SHA256, "toolchain/pins.env");
    assert_eq!(hex::encode(Sha256::digest(GENESIS_VK)), GENESIS_VK_SHA256, "the compiled-in bytes");
}

// ---- the verifier's refusals and their blame (Story 14.8) ---------------------------------------------------

/// **`Error::Internal` is a NODE fault, never the sender's**: the mapping, each arm. (`validate` itself is driven through a faulting verifier in
/// `tests/story_14_8.rs` and, on the block and relay paths, in the state tests.)
#[test]
fn a_verifier_fault_maps_to_a_node_fault_and_a_bad_proof_to_a_refusal() {
    use agc_plonk_verifier::Error as E;
    for e in [E::Internal, E::Key("x"), E::PublicInputCount { got: 1, want: 12 }] {
        assert!(matches!(map_verify_error(e), RejectReason::VerifierUnavailable(_)), "{e:?} is the node's fault");
    }
    for e in [
        E::ProofLength { got: 1 },
        E::PointUncompressed { slot: "Z" },
        E::PointIdentity { slot: "Z" },
        E::PointXNotCanonical { slot: "Z" },
        E::PointNotOnCurve { slot: "Z" },
        E::PointNotInSubgroup { slot: "Z" },
        E::PointSignFlag { slot: "Z" },
        E::ScalarNotCanonical { slot: "claimed[1] (l)" },
        E::NotTheOnlyEncoding,
    ] {
        assert_eq!(map_verify_error(e), RejectReason::ProofDecodeRejected(e), "{e:?} is the proof's encoding");
    }
    for e in [E::PublicInputNotCanonical { index: 0 }, E::DegenerateChallenge, E::DegenerateBatch, E::AlgebraicRelation, E::OpeningCheck] {
        assert_eq!(map_verify_error(e), RejectReason::ProofVerificationFailed, "{e:?} is a bad proof");
    }
}

/// A faulting verifier answers `VerifierUnavailable`, which no path scores against a sender (`AgcStateError::is_this_nodes_fault`, the junk defence).
#[test]
fn a_faulting_verifier_refuses_with_the_node_fault_reason_through_validate() {
    let mut v = PaymentValidator::faulting();
    let mut roots = RootWindow::in_memory();
    let nulls = NullifierSet::in_memory();
    let mut tx = base_tx();
    roots.push(0, tx.root).unwrap();
    tx.epoch = phase1_math::epoch_at_height(1);
    // Story 24.7a (DW-2111): `validate` now checks the proof's own codec before the verifier, so a proof that reaches the faulting verifier must be canonical: G1's
    // generator in each of the nine point slots, every scalar zero (an all-zero proof is refused by the codec, by name, and never reaches the verifier).
    let mut proof = vec![0u8; PROOF_LEN];
    for o in [0usize, 32, 64, 96, 128, 160, 192, 224, 448] {
        proof[o] = 0x80;
        proof[o + 31] = 1;
    }
    tx.proof = proof;
    assert!(matches!(v.validate(&tx, 1, &roots, &nulls), Err(RejectReason::VerifierUnavailable(_))));
}

mod story_14_8;
mod story_14_8a;
mod story_14_12;
mod story_24_7a;
mod story_18_21;

/// ⭐ **Story 13.8 (D-222 §2): no config, CLI, env var, signed item or checkpoint path reaches a verification key.** A later proof system's key
/// row is admitted only by a hard fork, i.e. compiled in. A static scan of every production source line in this crate: `GENESIS_VK` is
/// `include_bytes!` of the committed file and is named only by the payment validator; `check_vk` (the one
/// place a key is taken as an argument) is crate-private; and no non-test line reads an environment variable, a file or a CLI/config value
/// together with a verification key.
/// The lines of `text` that are not part of an item marked `#[cfg(test)]` (a `use`, a variant, a `fn`, an `impl` or a `mod`): from the
/// attribute, any further attributes and doc comments, then the item itself up to the `;` or `,` that ends it on brace depth 0, or the
/// `}` that closes its body. Line numbers are kept (a skipped line is replaced by an empty one) so a failure names the real line.
fn without_cfg_test_items(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut skipping = false;
    let mut depth: i64 = 0;
    let mut opened = false;
    for line in text.lines() {
        let code = line.split("//").next().unwrap_or("");
        let trimmed = line.trim();
        if !skipping && trimmed.starts_with("#[cfg(test)]") {
            skipping = true;
            depth = 0;
            opened = false;
            out.push('\n');
            continue;
        }
        if skipping {
            if !opened && (trimmed.is_empty() || trimmed.starts_with("#[") || trimmed.starts_with("///") || trimmed.starts_with("//")) {
                out.push('\n');
                continue;
            }
            for c in code.chars() {
                match c {
                    '{' | '(' | '[' => {
                        depth += 1;
                        opened = true;
                    },
                    '}' | ')' | ']' => depth -= 1,
                    _ => {},
                }
            }
            let ended = depth <= 0 && (code.trim_end().ends_with(';') || code.trim_end().ends_with(',') || code.trim_end().ends_with('}'));
            if ended || (depth <= 0 && opened && code.trim_end().ends_with('}')) {
                skipping = false;
            }
            out.push('\n');
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

#[test]
fn without_cfg_test_items_drops_only_the_marked_items() {
    let src = "use a;\n#[cfg(test)]\nuse b;\npub enum E {\n    Real(K),\n    #[cfg(test)]\n    StandIn,\n    /// doc\n    #[cfg(test)]\n    Faulting,\n}\nfn prod() { real(); }\n#[cfg(test)]\nfn t() {\n    if x { hidden_call(); }\n}\nfn after() { verify(); }\n#[cfg(test)]\nmod tests {\n    fn z() {}\n}\n";
    let p = without_cfg_test_items(src);
    assert_eq!(p.lines().count(), src.lines().count(), "line numbers kept");
    for kept in ["use a;", "pub enum E {", "Real(K),", "fn prod() { real(); }", "fn after() { verify(); }"] {
        assert!(p.contains(kept), "{kept} is production code");
    }
    for gone in ["use b;", "StandIn", "Faulting", "fn t()", "hidden_call", "fn z()"] {
        assert!(!p.contains(gone), "{gone} is test-only");
    }
}

#[test]
fn no_config_cli_env_signed_item_or_checkpoint_path_reaches_a_verification_key() {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    walk(&src, &mut files);
    assert!(files.len() > 100, "the scan found the crate");
    let mut users = std::collections::BTreeSet::new();
    for f in &files {
        let rel = f.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
        // Test files are not production code.
        if rel.contains("/tests/") || rel.ends_with("tests.rs") {
            continue;
        }
        let text = std::fs::read_to_string(f).unwrap();
        // Production part of the file: every line that is not inside a `#[cfg(test)]` item (Story 14.8 review: cutting at the FIRST
        // `#[cfg(test)]` hid all of `proof_check.rs`, whose first one is a `use` on line 5, above the one place a proof is judged).
        let prod = without_cfg_test_items(&text);
        if rel == "validation/payment/proof_check.rs" {
            assert!(prod.contains("agc_plonk_verifier::verify(vk, proof, words)"), "the scan sees the real verification step: {prod}");
            assert!(!prod.contains("standin_proof("), "the scan's production view of proof_check.rs holds no test-only item");
        }
        for (n, line) in prod.lines().enumerate() {
            let code = line.split("//").next().unwrap();
            if code.contains("GENESIS_VK") && !code.contains("GENESIS_VK_") {
                users.insert(rel.clone());
            }
            // Story 14.8a: the second compiled-in key has the same rule (the pin `GENESIS_VK_TWO_INPUT_SHA256` is data, not the key).
            if code.contains("GENESIS_VK_TWO_INPUT") && !code.contains("GENESIS_VK_TWO_INPUT_") {
                users.insert(rel.clone());
            }
            let low = code.to_lowercase();
            let names_a_key = low.contains("verification_key") || low.contains("genesis_vk") || low.contains("vk_path") || low.contains("vk_file")
                || low.contains(".vk\"") || low.contains("agc_payment.vk") || low.contains("agc_payment2.vk");
            let reads_outside = low.contains("env::var") || low.contains("fs::read") || low.contains("file::open") || low.contains("clap");
            assert!(!(names_a_key && reads_outside), "{rel}:{}: a verification key must be compiled in, never read: {line}", n + 1);
        }
    }
    // `blocks/genesis_kats.rs` (Story 26.1): the manifest's known answer for the verifier runs it on the committed payments under the compiled-in keys and
    // only hashes its verdicts; it takes no key and no input from outside the binary.
    assert_eq!(
        users.into_iter().collect::<Vec<_>>(),
        vec!["blocks/genesis_kats.rs".to_string(), "validation/payment/mod.rs".to_string()],
        "only the payment validator and the manifest's known answer name the compiled-in keys (Story 14.8: the child-process verifier is gone)"
    );
    let m = std::fs::read_to_string(src.join("validation/payment/mod.rs")).unwrap();
    assert!(m.contains("pub const GENESIS_VK: &[u8] = include_bytes!("), "the key is a compiled-in constant");
    assert!(m.contains("pub const GENESIS_VK_TWO_INPUT: &[u8] = include_bytes!("), "Story 14.8a: and so is the two-input key");
    assert!(m.contains("pub(crate) fn check_vk(shape: Shape, bytes: &[u8], pin: &str)"), "the one function that takes a key is crate-private");
    assert!(!m.contains("pub fn check_vk(") && !m.contains("pub fn build("));
    assert!(m.contains("check_vk(Shape::OneInput, GENESIS_VK, GENESIS_VK_SHA256)"), "and its production callers pass the constants of one shape each");
    assert!(m.contains("check_vk(Shape::TwoInput, GENESIS_VK_TWO_INPUT, GENESIS_VK_TWO_INPUT_SHA256)"));
    assert_eq!(m.matches("check_vk(Shape::").count(), 2, "exactly two production calls, one per key");
}
