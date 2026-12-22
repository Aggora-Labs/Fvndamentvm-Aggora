// Copyright 2026. The AggoraCoin Project
//
// Story 14.8a (D-234 section 3, D-222's first real use, D-813, DW-827): **the two-input payment rides its own list, through the live chain state.**
// One nullifier set spans both lists (I-11): a nullifier spent in either is refused in the other, in history, in a block and in a transaction. Both
// tuples are on the live roster or the payment is refused by name (the tuple named). The pair has ONE order, refused before any verification. Both
// tuples are credited exactly as `reference/phase1-math` computes them, across a rewind and a re-apply. The fee floor is D-25 on the payment's own
// 793 B.
//   cd node && cargo test --release -p tari_core --lib story_14_8a -- --test-threads=1
use std::{cell::Cell, rc::Rc};

use super::*;
use crate::{
    agc_service::mempool::{AgcMempool, AgcMempoolError},
    chain_storage::agc_state::audit::audit_city_counters,
    validation::{k_table_for_test, payment::{TupleSlot, TwoInputPayment}},
};

/// The REAL validator's checks (`PaymentValidator`, every cheap rule in its order) with the stand-in proof step, counting how many payments reached
/// the expensive half: the gate sits between the cheap checks and the proof, so a refusal before it costs zero verifications.
struct Counting {
    inner: PaymentValidator,
    verifications: Rc<Cell<usize>>,
}

impl PaymentCheck for Counting {
    fn set_blocks_per_epoch(&mut self, blocks_per_epoch: u64) {
        self.inner.set_blocks_per_epoch(blocks_per_epoch);
    }

    fn check(&mut self, tx: &PaymentTransaction, height: u64, roots: &RootWindow, nullifiers: &NullifierSet) -> Result<(), RejectReason> {
        let n = self.verifications.clone();
        self.inner
            .validate_gated(tx, height, roots, nullifiers, &mut || {
                n.set(n.get() + 1);
                true
            })
            .map_err(ungate)
    }

    fn check_two_input(&mut self, tx: &TwoInputPayment, height: u64, roots: &RootWindow, nullifiers: &NullifierSet) -> Result<(), RejectReason> {
        let n = self.verifications.clone();
        self.inner
            .validate_two_input_gated(tx, height, roots, nullifiers, &mut || {
                n.set(n.get() + 1);
                true
            })
            .map_err(ungate)
    }
}

fn ungate(g: GatedReject) -> RejectReason {
    match g {
        GatedReject::Rejected(r) => r,
        GatedReject::GateDenied => unreachable!("this gate always opens"),
    }
}

fn counting_state() -> (AgcChainState<Counting>, Rc<Cell<usize>>) {
    let verifications = Rc::new(Cell::new(0));
    let check = Counting { inner: PaymentValidator::standin(), verifications: verifications.clone() };
    let mut s = AgcChainState::open_with(NET, rules(), Box::new(MemAtomicStore::new()), check, randomx()).expect("open");
    s.apply_genesis().expect("genesis");
    (s, verifications)
}

/// A two-input payment the real validator (with the stand-in proof) accepts at the next height: the right epoch, the window's root, the given fee.
fn honest_two<V: PaymentCheck>(s: &AgcChainState<V>, n: u64, fee: u64) -> TwoInputPayment {
    let height = s.tip_height().unwrap().unwrap() + 1;
    TwoInputPayment { epoch: phase1_math::epoch_at_height_in(height, EPOCH_LEN), fee, ..two_input(n, root_now(s)) }.sealed_standin()
}

// ---- (a) one nullifier set, both lists ----------------------------------------------------------------------------------------------------

/// A nullifier spent in the FIRST list is refused in the second, and one spent in the second (either slot) is refused in the first, by the one set.
#[test]
fn story_14_8a_a_nullifier_spent_in_either_list_is_refused_in_the_other_in_history() {
    // One-input first, then a two-input payment spending it in slot a.
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let one = payment(1, root);
    let b = build(&mut s, Build::new(vec![one.clone()], 20));
    s.apply_block(&b).expect("the one-input payment spends it");
    let root = root_now(&s);
    let reuse = TwoInputPayment { nf_a: one.nullifier, ..two_input(1, root) };
    assert!(reuse.nullifiers_are_canonical());
    let b = build(&mut s, Build::unchecked(Vec::new(), 21).with_two_input(vec![reuse]));
    assert_rejected_and_unchanged(&mut s, &b, "a two-input payment re-spending a one-input nullifier", |e| {
        matches!(e, AgcStateError::TwoInputPayment { index: 0, reason: RejectReason::NullifierAlreadySpent })
    });

    // Two-input first, then a one-input payment spending each of its nullifiers.
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let two = two_input(2, root);
    let b = build(&mut s, Build::new(Vec::new(), 20).with_two_input(vec![two.clone()]));
    s.apply_block(&b).expect("the two-input payment spends both");
    for nf in two.nullifiers() {
        assert!(s.nullifiers().unwrap().contains(&nf).unwrap(), "both nullifiers are in the ONE set");
    }
    for (seed, nf) in [(21u64, two.nf_a), (22, two.nf_b)] {
        let root = root_now(&s);
        let again = PaymentTransaction { nullifier: nf, ..payment(seed, root) };
        let b = build(&mut s, Build::unchecked(vec![again], seed));
        assert_rejected_and_unchanged(&mut s, &b, "a one-input payment re-spending a two-input nullifier", |e| {
            matches!(e, AgcStateError::Payment { index: 0, reason: RejectReason::NullifierAlreadySpent })
        });
    }
}

/// Inside ONE block: a one-input payment and a two-input payment sharing a nullifier (in either slot), and two two-input payments sharing one, are
/// refused as one duplicate, the block refused and nothing staged.
#[test]
fn story_14_8a_a_nullifier_spent_in_either_list_is_refused_in_the_other_within_a_block() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let one = payment(1, root);
    // Slot a, slot b (the two-input payment's nullifiers are 5,000,000+, the one-input's 1,000,001: a stays below b in both).
    let in_a = TwoInputPayment { nf_a: one.nullifier, ..two_input(1, root) };
    let in_b = TwoInputPayment { nf_a: small(10), nf_b: one.nullifier, ..two_input(1, root) };
    assert!(in_a.nullifiers_are_canonical() && in_b.nullifiers_are_canonical());
    for (what, two, index) in [("slot a", in_a, 1usize), ("slot b", in_b, 2)] {
        let b = build(&mut s, Build::unchecked(vec![one.clone()], 20).with_two_input(vec![two]));
        assert_rejected_and_unchanged(&mut s, &b, what, |e| matches!(e, AgcStateError::DuplicateNullifierInBlock { index: i } if *i == index));
    }
    // Two two-input payments sharing a nullifier (the first's b is the second's a).
    let first = two_input(3, root);
    let second = TwoInputPayment { nf_a: first.nf_b, ..two_input(4, root) };
    let b = build(&mut s, Build::unchecked(Vec::new(), 21).with_two_input(vec![first, second]));
    assert_rejected_and_unchanged(&mut s, &b, "two two-input payments", |e| matches!(e, AgcStateError::DuplicateNullifierInBlock { index: 2 }));
    // Control: the one-input payment and a two-input payment of distinct nullifiers land together.
    let b = build(&mut s, Build::new(vec![one], 22).with_two_input(vec![two_input(5, root)]));
    s.apply_block(&b).expect("distinct nullifiers in both lists");
}

/// Inside ONE transaction: `nf_a == nf_b` is refused on the block path (the one duplicate check, before any payment is checked) and by
/// the validator (`NullifiersNotCanonical`, before the root, the set or the proof).
#[test]
fn story_14_8a_a_nullifier_spent_in_either_list_is_refused_in_the_other_within_a_transaction() {
    let calls = Rc::new(Cell::new(0));
    let mut s = started(ModelCheck { calls: calls.clone(), ..Default::default() });
    extend(&mut s, 3, 10);
    assert_eq!(calls.get(), 0, "coinbase-only blocks check no payment");
    let root = root_now(&s);
    let twice = TwoInputPayment { nf_b: small(5_000_000 + 2), ..two_input(1, root) };
    assert_eq!(twice.nf_a, twice.nf_b);
    let b = build(&mut s, Build::unchecked(Vec::new(), 20).with_two_input(vec![twice.clone()]));
    assert_rejected_and_unchanged(&mut s, &b, "one note twice in one transaction", |e| {
        matches!(e, AgcStateError::DuplicateNullifierInBlock { index: 1 })
    });
    assert_eq!(calls.get(), 0, "refused before any payment check");
    let mut v = PaymentValidator::standin();
    let mut asked = 0;
    let r = v.validate_two_input_gated(&twice.sealed_standin(), 1, &RootWindow::in_memory(), &NullifierSet::in_memory(), &mut || {
        asked += 1;
        true
    });
    assert_eq!(r, Err(GatedReject::Rejected(RejectReason::NullifiersNotCanonical)));
    assert_eq!(asked, 0, "zero verifications");
}

// ---- (b) both tuples on the live roster -----------------------------------------------------------------------------------------------------

/// A city off the roster on tuple a, or on tuple b, is refused by name with the tuple named, on the block path and the pool path, before any proof.
/// (A city ADDED but not yet admitted, and a REMOVED city, are the same refusal through the same function: `story_10_4` and `story_10_5` drive a
/// two-input payment into each.)
#[test]
fn story_14_8a_a_city_off_the_roster_on_either_tuple_is_refused() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let off = phase1_math::CITY_COUNT as u32 + 5;
    let off16 = off as u16;
    for (slot, two) in [
        (TupleSlot::A, TwoInputPayment { city_a: off16, owed_a: 9, ..two_input(1, root) }),
        (TupleSlot::B, TwoInputPayment { city_b: off16, owed_b: 9, ..two_input(2, root) }),
    ] {
        let b = build(&mut s, Build::unchecked(Vec::new(), 20).with_two_input(vec![two.clone()]));
        assert_rejected_and_unchanged(&mut s, &b, "a tuple off the roster", |e| {
            matches!(e, AgcStateError::TwoInputPayment { index: 0, reason: RejectReason::Tuple { slot: sl, reason } }
                if *sl == slot && **reason == RejectReason::CityNotOnRoster { city: off }) && e.is_the_blocks_fault()
        });
        let calls = Rc::new(Cell::new(0));
        let mut pool = AgcMempool::new(ModelCheck { calls: calls.clone(), ..Default::default() });
        let got = pool.submit(two, &s);
        assert!(
            matches!(&got, Err(AgcMempoolError::Rejected(RejectReason::Tuple { slot: sl, reason })) if *sl == slot && **reason == RejectReason::CityNotOnRoster { city: off }),
            "{got:?}"
        );
        assert_eq!((pool.len(), calls.get()), (0, 0), "refused before the payment check");
    }
    // Story 24.7a P4: removed, a city past the circuit's bound cannot be built in memory (the city is a `u16`, DW-2106); the message boundary refuses it by name.
    let mut pool = AgcMempool::new(ModelCheck::default());
    // Control: both tuples on the roster, admitted.
    pool.submit(two_input(4, root), &s).expect("both cities on the roster");
}

// ---- (c) one order -----------------------------------------------------------------------------------------------------------------------

/// The pair has ONE encoding: `nf_a > nf_b` (the same spend with its inputs swapped) is refused by name before any verification, on the
/// block path through the real validator's cheap checks; the canonical order of the very same pair is accepted.
#[test]
fn story_14_8a_the_nullifier_pair_has_one_order() {
    let (mut s, verifications) = counting_state();
    extend(&mut s, 3, 10);
    let honest = honest_two(&s, 1, 708_942);
    let swapped = TwoInputPayment { nf_a: honest.nf_b, nf_b: honest.nf_a, ..honest.clone() }.sealed_standin();
    assert!(!swapped.nullifiers_are_canonical());
    let before = verifications.get();
    let b = build(&mut s, Build::unchecked(Vec::new(), 20).with_two_input(vec![swapped]));
    assert_rejected_and_unchanged(&mut s, &b, "the inputs swapped", |e| {
        matches!(e, AgcStateError::TwoInputPayment { index: 0, reason: RejectReason::NullifiersNotCanonical }) && e.is_the_blocks_fault()
    });
    assert_eq!(verifications.get(), before, "zero verifications for an unordered pair");
    let b = build(&mut s, Build::new(Vec::new(), 21).with_two_input(vec![honest]));
    s.apply_block(&b).expect("the canonical order of the same pair");
    assert!(verifications.get() > before, "and the honest one was verified");
}

// ---- (d) both tuples credited -----------------------------------------------------------------------------------------------------------

/// A block mixing both lists credits each city exactly the sum of `phase1_math::owed` over the tuples naming it (a one-input payment's one, a
/// two-input payment's two); a rewind takes it all back and a re-apply puts it all back; the public re-addition agrees.
#[test]
fn story_14_8a_both_tuples_are_credited_as_phase1_math_computes_across_a_reorg() {
    let t = k_table_for_test();
    let owed = |amount: u64, age: u32| u64::try_from(phase1_math::owed(u128::from(amount), t.k(age))).unwrap();
    let mut s = started(ModelCheck::default());
    let mut chain = extend(&mut s, 3, 10);
    let root = root_now(&s);
    let (c1, c2) = (3u32, 4u32);
    let one = owing(1, root, c1, owed(5_000_000_000, 7));
    let two = TwoInputPayment {
        city_a: c2 as u16,
        owed_a: owed(2_000_000_000, 30),
        city_b: c1 as u16,
        owed_b: owed(9_000_000_000, 2),
        ..two_input(1, root)
    };
    assert!(one.owed > 0 && two.owed_a > 0 && two.owed_b > 0, "every tuple owes something");
    let want_c1 = u128::from(one.owed) + u128::from(two.owed_b);
    let want_c2 = u128::from(two.owed_a);
    let at = |s: &AgcChainState<ModelCheck>| (s.cities().unwrap().demurrage_in(c1).unwrap(), s.cities().unwrap().demurrage_in(c2).unwrap());
    let before = at(&s);
    let b = build(&mut s, Build::new(vec![one], 20).with_two_input(vec![two]));
    let applied = s.apply_block(&b).expect("a block of both lists");
    assert_eq!(applied.leaves_appended - usize::from(s.block_has_matured_leaf(b.header.height)), 4, "two leaves a payment of either shape");
    assert_eq!(at(&s), (before.0 + want_c1, before.1 + want_c2), "each city its own owed, both tuples");
    // Rewind: everything back. Re-apply: everything again.
    let tip = s.tip_height().unwrap().unwrap();
    s.rewind_to(tip - 1).expect("rewind");
    assert_eq!(at(&s), before);
    for nf in b.body.spent_nullifiers() {
        assert!(!s.nullifiers().unwrap().contains(&nf).unwrap(), "both lists' nullifiers are unspent again");
    }
    s.apply_block(&b).expect("re-apply");
    assert_eq!(at(&s), (before.0 + want_c1, before.1 + want_c2));
    chain.push(b);
    audit_city_counters(&s, chain.iter()).expect("the public re-addition of both lists' tuples agrees");
}

// ---- (e) the fee floor --------------------------------------------------------------------------------------------------------------------

/// D-25 on the payment's OWN 793 bytes: `894 x 793 = 708,942` atomic units. One unit less is refused by name before any verification; the floor
/// itself is accepted. No constant is added (`FEE_PRICE_PER_BYTE` is D-25's).
#[test]
fn story_14_8a_the_fee_floor_is_d25_on_793_bytes() {
    assert_eq!(phase1_math::FEE_PRICE_PER_BYTE * 793, 708_942);
    let (mut s, verifications) = counting_state();
    extend(&mut s, 3, 10);
    let short = honest_two(&s, 1, 708_941);
    let before = verifications.get();
    let b = build(&mut s, Build::unchecked(Vec::new(), 20).with_two_input(vec![short]));
    assert_rejected_and_unchanged(&mut s, &b, "one atomic unit under the floor", |e| {
        matches!(e, AgcStateError::TwoInputPayment { index: 0, reason: RejectReason::FeeBelowFloor { fee: 708_941, wire_size: 793, required: 708_942 } })
    });
    assert_eq!(verifications.get(), before, "refused before the proof");
    let at_floor = honest_two(&s, 2, 708_942);
    let b = build(&mut s, Build::new(Vec::new(), 21).with_two_input(vec![at_floor]));
    s.apply_block(&b).expect("the floor is enough");
}

// ---- T4: the wallet reads (the per-list junk charge is in `validation/payment/tests/story_14_8a.rs`: JR-9 item 3 keeps the defence out of chain_storage) ------------------------------------------------------------------------------------------------

/// The wallet-facing reads (Story 9.5) serve the two-input payments' outputs too, in LEAF order: after the matured coinbase, the one-input
/// payment's two, then the two-input payment's two (each output's own tag, ciphertext and commitment); a pruned record answers
/// the same.
#[test]
fn story_14_8a_the_wallet_reads_return_two_input_outputs_in_leaf_order() {
    use crate::{
        blocks::agc_block::pruned::prune_block_bytes,
        chain_storage::{
            agc_block_store::{Kept, KeptBlockStore},
            agc_selector::{read_ciphertexts, read_encrypted_outputs},
        },
        validation::payment::PaymentOutputs,
    };
    let mut s = started(ModelCheck::default());
    let mut store = KeptBlockStore::in_memory();
    for b in extend(&mut s, 3, 10) {
        store.put(b.header.height, &b.to_bytes().unwrap()).unwrap();
    }
    let root = root_now(&s);
    let one = payment(1, root);
    let two = two_input(1, root);
    let b = build(&mut s, Build::new(vec![one.clone()], 20).with_two_input(vec![two.clone()]));
    s.apply_block(&b).unwrap();
    let h = b.header.height;
    let bytes = b.to_bytes().unwrap();
    store.put(h, &bytes).unwrap();
    let lead = u32::from(s.block_has_matured_leaf(h));
    let pass1 = read_encrypted_outputs(&s, &mut store, h, h + 1, None).unwrap();
    let outs = &pass1.blocks[0].outputs;
    assert_eq!(outs.iter().map(|o| o.offset).collect::<Vec<_>>(), (lead..lead + 4).collect::<Vec<_>>(), "four outputs, in leaf order");
    assert_eq!(
        outs.iter().map(|o| o.tag).collect::<Vec<_>>(),
        vec![one.carried.tag0, one.carried.tag1, two.carried.tag0, two.carried.tag1]
    );
    assert!(outs.iter().all(|o| o.trailer.is_none()), "these payments carry no trailer");
    let pass2 = read_ciphertexts(&s, &mut store, h, &[lead + 2, lead + 3]).unwrap();
    assert_eq!(pass2.outputs[0].commitment, two.out0);
    assert_eq!(pass2.outputs[0].ciphertext, two.carried.ct0.to_vec());
    assert_eq!(pass2.outputs[1].commitment, two.out1);
    assert_eq!(pass2.outputs[1].ciphertext, two.carried.ct1.to_vec());
    // The leaves the tree holds at those offsets are the two-input outputs (the read and the tree agree).
    let first = s.record(h).unwrap().unwrap().first_index;
    assert_eq!(s.notes().unwrap().commitment(first + u64::from(lead) + 2).unwrap(), Some(two.out0));
    assert_eq!(s.notes().unwrap().commitment(first + u64::from(lead) + 3).unwrap(), Some(two.out1));
    // A pruned record serves the same outputs.
    let pruned = prune_block_bytes(NET, &bytes).unwrap();
    let full: Vec<PaymentOutputs> = s.payments_of_kept(&Kept::Full(bytes)).unwrap();
    assert_eq!(s.payments_of_kept(&Kept::Pruned(pruned)).unwrap(), full);
    assert_eq!(full.len(), 2);
    assert_eq!(full[1], PaymentOutputs::from(&two));
}

// ---- Story 21.19 (D-835): the nullifiers the wallet read serves ----------------------------------------------------------------------------

/// ⭐ **I/O row N9: the served nullifiers are the block bodies' own, for both payment lists, in the block's order.** A block with two one-input and
/// two two-input payments, then a coinbase-only block: pass 1 serves exactly the six nullifiers of the first (the one-input list's, then each
/// two-input payment's a and b) and none for the second. They are read from the block, not rebuilt: every one is a nullifier the chain now holds as
/// spent. The pruned record of the same block answers the same bytes.
///   cd node && cargo test --release -p tari_core --lib story_21_19 -- --test-threads=1
#[test]
fn story_21_19_the_served_nullifiers_are_the_blocks_own() {
    use crate::{
        blocks::agc_block::pruned::prune_block_bytes,
        chain_storage::{agc_block_store::KeptBlockStore, agc_selector::read_encrypted_outputs},
    };
    let mut s = started(ModelCheck::default());
    let mut store = KeptBlockStore::in_memory();
    for b in extend(&mut s, 3, 10) {
        store.put(b.header.height, &b.to_bytes().unwrap()).unwrap();
    }
    let root = root_now(&s);
    let ones = vec![payment(1, root), payment(2, root)];
    let twos = vec![two_input(1, root), two_input(2, root)];
    let b = build(&mut s, Build::new(ones, 20).with_two_input(twos));
    s.apply_block(&b).unwrap();
    let h = b.header.height;
    let bytes = b.to_bytes().unwrap();
    store.put(h, &bytes).unwrap();
    let empty = extend(&mut s, 1, 10).remove(0);
    store.put(empty.header.height, &empty.to_bytes().unwrap()).unwrap();

    // What the BLOCK BODY publishes, in the block's order: the oracle is the body's two lists themselves.
    let want: Vec<[u8; 32]> = b
        .body
        .payments
        .iter()
        .map(|p| p.nullifier)
        .chain(b.body.two_input_payments.iter().flat_map(|p| [p.nf_a, p.nf_b]))
        .collect();
    assert_eq!(want.len(), 6, "two one-input payments and two two-input payments");
    assert_eq!(want.iter().collect::<std::collections::BTreeSet<_>>().len(), 6, "all distinct, so a swap or a repeat is visible");

    let whole = read_encrypted_outputs(&s, &mut store, h, h + 2, None).unwrap();
    assert_eq!(whole.blocks.len(), 2);
    assert_eq!(whole.blocks[0].nullifiers, want);
    assert_eq!(whole.blocks[0].outputs.len(), 8, "two outputs a payment: at least one nullifier per two outputs, at most one per output");
    assert!(whole.blocks[1].nullifiers.is_empty() && whole.blocks[1].outputs.is_empty(), "a block with no payment publishes none");
    let spent = s.nullifiers().unwrap();
    assert!(want.iter().all(|n| spent.contains(n).unwrap()), "each is a nullifier the chain holds as spent");

    // A pruning node serves them from the pruned record: the same bytes.
    let pruned = prune_block_bytes(NET, &bytes).unwrap();
    store.replace_with_pruned(h, &pruned).unwrap();
    assert_eq!(read_encrypted_outputs(&s, &mut store, h, h + 2, None).unwrap(), whole);
}

// ---- (g) review of Story 14.8a: a node's own fault never lists a block --------------------------------------------------------------------

/// H-1 (Heiko; code review item 1): a storage fault on tuple b of a two-input payment is THIS node's, never the block's. `check_payment_cities` builds
/// exactly this error (`TwoInputPayment { index, reason: RejectReason::in_tuple(slot, reason) }`) from a store-read fault; before the fix the fault was
/// wrapped in a `Tuple`, the three outer-reason checks missed it, the block was bad-listed and its payment dropped from templates. A verdict on the
/// tuple (off the roster) still names the tuple and is still the block's fault, so the fix narrows nothing else.
#[test]
fn story_14_8a_a_fault_of_this_node_on_tuple_b_never_lists_the_block() {
    let s = started(ModelCheck::default());
    for fault in [RejectReason::Internal("disk read error".into()), RejectReason::VerifierUnavailable("down".into())] {
        for slot in [TupleSlot::A, TupleSlot::B] {
            let reason = RejectReason::in_tuple(slot, fault.clone());
            assert_eq!(reason, fault, "a fault of this node is never wrapped as a tuple's verdict");
            let e = AgcStateError::TwoInputPayment { index: 0, reason };
            assert!(!e.is_the_blocks_fault(), "never a verdict that lists the block: {e:?}");
            assert!(e.is_this_nodes_fault(), "the node's own fault: {e:?}");
            assert_eq!(s.blamed_payment(&e, 1, 1), None, "a template keeps the payment through an outage");
        }
    }
    // Control: a verdict on tuple b names it, lists the block and blames the payment at its place in effect order (after the one-input list).
    let verdict = RejectReason::in_tuple(TupleSlot::B, RejectReason::CityNotOnRoster { city: 7 });
    assert!(matches!(&verdict, RejectReason::Tuple { slot: TupleSlot::B, .. }), "{verdict:?}");
    let e = AgcStateError::TwoInputPayment { index: 0, reason: verdict };
    assert!(e.is_the_blocks_fault());
    assert!(!e.is_this_nodes_fault());
    assert_eq!(s.blamed_payment(&e, 1, 1), Some(1));
}

/// Code review item 2 (13.8's rule, the second list): a two-input payment whose byte 0 is in the reserved range `0x31..=0xFF` refuses the block by
/// name, and the block is NEVER bad-listed (a later version may give the byte a meaning). Control: the unmutated bytes apply.
#[test]
fn story_14_8a_a_reserved_byte0_on_the_second_list_is_never_bad_listed() {
    use crate::{blocks::agc_block::AgcBlockError, validation::payment::WireError};
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let two = two_input(1, root);
    let wire = two.to_wire_bytes().expect("encode the payment");
    let b = build(&mut s, Build::new(Vec::new(), 20).with_two_input(vec![two]));
    let bytes = b.to_bytes().expect("encode");
    let at = bytes.windows(wire.len()).position(|w| w == wire.as_slice()).expect("the payment's bytes sit inside the block's");
    for byte in [0x31u8, 0xFF] {
        let mut bad = bytes.clone();
        bad[at] = byte;
        let direct = AgcBlock::from_bytes(&bad).err();
        assert_eq!(direct, Some(AgcBlockError::TwoInputPayment { index: 0, source: WireError::ReservedRange { byte } }));
        let e = s.apply_block_bytes(&bad).expect_err("a reserved two-input payment");
        assert!(
            matches!(&e, AgcStateError::Block(AgcBlockError::TwoInputPayment { index: 0, source: WireError::ReservedRange { .. } })),
            "{e:?}"
        );
        assert!(!e.is_the_blocks_fault(), "never a verdict that lists the block");
        assert!(!e.is_this_nodes_fault());
        assert_eq!(s.bad_blocks().len(), 0, "never bad-listed");
    }
    s.apply_block_bytes(&bytes).expect("the honest block applies");
}
