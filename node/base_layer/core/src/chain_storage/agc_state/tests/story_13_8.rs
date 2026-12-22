// Copyright 2026. The AggoraCoin Project
//
// Story 13.8 (D-222, Q-C39): the payment proof system can be replaced after genesis at zero bytes, because byte 0 of a v1 payment is the top
// byte of a canonical big-endian `root` (never above 0x30) and `0x31..=0xFF` is RESERVED and refused FIRST, before the ~0.5 ms decompress.
// A later proof system arrives as a new body list, never as a variant of this one. ⛔ Reserved means refused, for ever.
//   cd node && cargo test --release -p tari_core --lib story_13_8 -- --test-threads=1
use tari_common::configuration::Network;
use tari_storage::lmdb_store::LMDBConfig;

use super::*;
use crate::{
    agc_service::{FaultClass, FetchByShortIds},
    base_node::sync::agc_sync::{decode_fetched, AgcSyncError},
    chain_storage::{
        agc_selector::ChainModelHost,
        chain_model_driver::{ChainModelDriver, PaymentSubmitError},
    },
    validation::payment::{transaction_id_of_wire_bytes, WireError},
};

/// A well-formed wire payment (a canonical proof that verifies nothing), 751 B.
fn good_wire() -> Vec<u8> {
    payment(1, small(7)).to_wire_bytes().expect("encode")
}

/// A wire payment whose proof is NOT canonical (flag bits 00): reaching the codec gives `WireError::Proof`, so `ReservedRange` coming
/// back instead proves the codec was never reached.
fn junk_proof_wire(byte0: u8) -> Vec<u8> {
    let mut w = good_wire();
    w[crate::validation::payment::PAIR_STATEMENT_LEN] &= 0x3F; // flag bits 00: gnark's uncompressed form, which the strict codec refuses
    w[0] = byte0;
    w
}

#[test]
fn every_byte0_from_0x31_to_0xff_is_refused_before_decompress() {
    let mut n = 0;
    for b in 0x31..=0xFFu8 {
        // A proof the codec would refuse by name: only a check that runs BEFORE the codec returns `ReservedRange`.
        assert_eq!(
            PaymentTransaction::from_wire_bytes(&junk_proof_wire(b)).err(),
            Some(WireError::ReservedRange { byte: b }),
            "byte 0 = {b:#04x}"
        );
        // A well-formed payment with that byte: refused too (and never accepted unverified).
        let mut w = good_wire();
        w[0] = b;
        assert_eq!(PaymentTransaction::from_wire_bytes(&w).err(), Some(WireError::ReservedRange { byte: b }));
        // The wrong length does not change which comes first.
        assert_eq!(
            PaymentTransaction::from_wire_bytes(&w[..w.len() - 1]).err(),
            Some(WireError::ReservedRange { byte: b })
        );
        n += 1;
    }
    assert_eq!(n, 207, "0x31..=0xFF is 207 values");
    // Control: 0x30 is a legal top byte, so the codec IS reached and names the proof.
    assert!(matches!(
        PaymentTransaction::from_wire_bytes(&junk_proof_wire(0x30)).err(),
        Some(WireError::Proof(agc_plonk_verifier::Error::PointUncompressed { .. }))
    ));
    // Less than the fixed part: no byte 0 to judge on an empty input, and the pair-key codec (Story 24.7a, D-904) reads the flag next (offset 150), so the reason is
    // `NoFlag` (it was `WrongLength` when the length alone was checked).
    assert_eq!(PaymentTransaction::from_wire_bytes(&[]).err(), Some(WireError::NoFlag { flag_at: 150, found: 0 }));
}

#[test]
fn flipping_byte0_of_a_valid_payment_never_yields_a_second_accepted_encoding() {
    let good = good_wire();
    let want = PaymentTransaction::from_wire_bytes(&good).expect("control");
    let id = |w: &[u8]| transaction_id_of_wire_bytes(Network::LocalNet, w);
    for b in 0..=255u8 {
        let mut w = good.clone();
        w[0] = b;
        match PaymentTransaction::from_wire_bytes(&w) {
            Err(_) => assert!(b >= 0x31 || b != good[0], "only a changed byte may be refused: {b:#04x}"),
            Ok(tx) => {
                // Accepted means a canonical encoding of what it decodes to (one encoding per payment) ...
                assert_eq!(tx.to_wire_bytes().expect("re-encode"), w, "{b:#04x}");
                // ... and a different byte 0 is a different payment with a different id, never the same one twice.
                if b == good[0] {
                    assert_eq!(tx.to_wire_bytes().unwrap(), want.to_wire_bytes().unwrap());
                } else {
                    assert_ne!(tx.root, want.root);
                    assert_ne!(id(&w), id(&good), "{b:#04x}");
                }
            },
        }
        if b >= 0x31 {
            assert!(PaymentTransaction::from_wire_bytes(&w).is_err(), "{b:#04x}");
        }
    }
}

#[test]
fn byte0_is_inside_the_transaction_id() {
    // Story 13.9 restated: byte 0 is the first byte of the STATEMENT, so it is inside H(statement), which is inside the id.
    let good = good_wire();
    let base = transaction_id_of_wire_bytes(Network::LocalNet, &good);
    for b in [0x01u8, 0x30, 0x31, 0xFF] {
        let mut w = good.clone();
        w[0] = b;
        assert_ne!(transaction_id_of_wire_bytes(Network::LocalNet, &w), base, "{b:#04x}");
    }
}

/// The submit path: refused as `Refused` (a verdict on the bytes, not `Banned`), before `submit_from`, so the junk defence is never
/// charged; nobody is banned; nothing is published.
#[test]
fn an_unknown_version_scores_zero_bans_nobody_and_is_never_bad_listed() {
    // ---- submit ----
    let dir = tempfile::tempdir().unwrap();
    let rules = crate::consensus::BaseNodeConsensusManager::builder(Network::LocalNet)
        .add_consensus_constants(tari_transaction_components::consensus::ConsensusConstantsBuilder::new(Network::LocalNet).build())
        .build()
        .expect("rules");
    let host = ChainModelHost::start(
        Network::LocalNet,
        rules,
        dir.path(),
        LMDBConfig::default(),
        crate::proof_of_work::randomx_factory::RandomXFactory::default(),
    )
    .expect("start");
    host.apply_genesis().expect("genesis");
    let bans = host.ban_policy().expect("a host has a ban policy");
    let queue = host.relay_queue().expect("queue");
    let sender = b"peer-13-8".to_vec();
    for b in [0x31u8, 0x80, 0xFF] {
        // Over and over: a score would accumulate into a drop and a ban if any were charged.
        for _ in 0..200 {
            match host.submit_payment(junk_proof_wire(b), sender.clone()) {
                Err(PaymentSubmitError::Refused(why)) => assert!(why.contains("reserved"), "{why}"),
                other => panic!("expected a plain refusal, got {other:?}"),
            }
        }
    }
    assert!(!bans.is_banned(&sender), "a reserved byte 0 bans nobody");
    assert_eq!(bans.banned_peers(), 0);
    assert!(queue.is_empty(), "and publishes nothing");

    // ---- relay fetch ----
    let p = payment(1, small(7));
    let ask = FetchByShortIds { nonce: 0, short_ids: vec![[1; 8]] };
    let e = decode_fetched(&ask, &[junk_proof_wire(0x31)]).expect_err("refused");
    assert!(matches!(e, AgcSyncError::PeerFault(ref m) if m.contains("reserved")), "{e:?}");
    assert_eq!(FaultClass::of_sync_error(&e), None, "an unnamed PeerFault is logged, never a ban");

    // ---- block decode ----
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let b = build(&mut s, Build::new(vec![payment(1, root)], 20));
    let bytes = b.to_bytes().expect("encode");
    let at = borsh::to_vec(&b.header).unwrap().len() + 64 + 4;
    for byte in [0x31u8, 0xFF] {
        let mut bad = bytes.clone();
        bad[at] = byte;
        let direct = AgcBlock::from_bytes(&bad).err();
        assert_eq!(direct, Some(AgcBlockError::Payment { index: 0, source: WireError::ReservedRange { byte } }));
        let e = s.apply_block_bytes(&bad).expect_err("a reserved payment");
        assert!(
            matches!(&e, AgcStateError::Block(AgcBlockError::Payment { index: 0, source: WireError::ReservedRange { .. } })),
            "{e:?}"
        );
        assert!(!e.is_the_blocks_fault(), "never a verdict that lists the block");
        assert!(!e.is_this_nodes_fault());
        assert_eq!(s.bad_blocks().len(), 0, "never bad-listed");
    }
    // Control: the unmutated bytes apply, so the refusal above was the byte and nothing else.
    s.apply_block_bytes(&bytes).expect("the honest block applies");
}

/// I-11, the list route: appending a list appends ONE root and moves none; a sixth payments-shaped list under its own label is a root of
/// its own. The five existing roots are the constants pinned before it, so a hard fork that adds the list leaves them where they were.
/// (The block-level counterpart is in `blocks::agc_block::tests`, `story_14_8a_the_five_existing_roots_do_not_move`, which replaced Story 13.8's placeholder.)
#[test]
fn one_nullifier_set_serves_every_payment_list() {
    // Today there is one payment list. This pins that the duplicate check and the set are NOT per list: a nullifier spent by one block is
    // refused in a later block by the single set, and one nullifier twice inside a block is refused by a check over the whole body.
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let first = payment(1, root);
    let b = build(&mut s, Build::new(vec![first.clone()], 20));
    s.apply_block(&b).expect("spends it");
    let again = PaymentTransaction { out0: small(9_000_001), out1: small(9_000_002), ..first.clone() };
    let b2 = build(&mut s, Build::unchecked(vec![again], 21));
    let e = s.apply_block(&b2).expect_err("the set remembers it");
    assert!(matches!(e, AgcStateError::Payment { index: 0, reason: RejectReason::NullifierAlreadySpent }), "{e:?}");
    // Inside one block, across the whole payment section.
    let r2 = root_now(&s);
    let twice = PaymentTransaction { out0: small(9_000_003), out1: small(9_000_004), ..payment(5, r2) };
    let b3 = build(&mut s, Build::unchecked(vec![payment(5, r2), twice], 22));
    assert!(matches!(s.apply_block(&b3), Err(AgcStateError::DuplicateNullifierInBlock { index: 1 })));
    // ⭐ Story 14.8a: the SECOND list (the two-input payments) is served by the same set and the same check. The nullifier the first list spent
    // above is refused in the second list's slot a; inside one block, a nullifier shared across the two lists is one duplicate.
    let r3 = root_now(&s);
    let reuse = crate::validation::payment::TwoInputPayment { nf_a: first.nullifier, ..two_input(1, r3) };
    let b4 = build(&mut s, Build::unchecked(Vec::new(), 23).with_two_input(vec![reuse]));
    let e = s.apply_block(&b4).expect_err("the one set remembers it for the second list too");
    assert!(matches!(e, AgcStateError::TwoInputPayment { index: 0, reason: RejectReason::NullifierAlreadySpent }), "{e:?}");
    let shared = crate::validation::payment::TwoInputPayment { nf_a: payment(6, r3).nullifier, ..two_input(2, r3) };
    let b5 = build(&mut s, Build::unchecked(vec![payment(6, r3)], 24).with_two_input(vec![shared]));
    assert!(matches!(s.apply_block(&b5), Err(AgcStateError::DuplicateNullifierInBlock { index: 1 })));
    // The structure: ONE nullifier store on the state, and the duplicate check takes the whole body (so a new list is added to it, not
    // given a set of its own). A source scan, so a second `NullifierSet` field or a per-list check shows up as a failing test.
    let src = include_str!("../mod.rs");
    // Every struct field of the set's type is called `nullifiers` (the engines' copy and the state's), none per list.
    for line in src.lines().filter(|l| l.trim_end().ends_with(": NullifierSet,") && !l.contains("&")) {
        assert_eq!(line.trim(), "nullifiers: NullifierSet,", "a nullifier set of its own: {line}");
    }
    assert!(src.contains("    nullifiers: NullifierSet,"), "the scan found the field");
    assert!(src.contains("fn check_distinct_nullifiers(body: &AgcBlockBody)"), "the duplicate check spans the whole body");
}

/// I-12: every amount that enters or leaves the note tree is public. For a block of payments the tree's net movement is computable from
/// public numbers alone: the coinbase (reward + fees - penalty) in, each payment's `owed` out to its city's counter and `fee` out to the
/// miner. The payment amounts themselves never appear.
#[test]
fn a_blocks_in_tree_balance_is_computable_from_public_amounts() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let city = 5u32;
    let payments: Vec<PaymentTransaction> =
        (0..4).map(|i| owing(100 + i, root, city, 1_000 * (i + 1))).collect();
    let (fees, owed): (u128, u128) =
        payments.iter().fold((0, 0), |(f, o), p| (f + u128::from(p.fee), o + u128::from(p.owed)));
    // ⭐ Story 14.8a: and a TWO-input payment in the second list, whose fee and BOTH owed amounts are public numbers too.
    let two = crate::validation::payment::TwoInputPayment { city_a: city as u16, owed_a: 333, city_b: city as u16, owed_b: 444, fee: 900_000, ..two_input(1, root) };
    let (fees, owed) = (fees + u128::from(two.fee), owed + u128::from(two.owed_a) + u128::from(two.owed_b));
    let before = s.cities().unwrap().demurrage_in(city).unwrap();
    let b = build(&mut s, Build::new(payments.clone(), 30).with_two_input(vec![two]));
    let applied = s.apply_block(&b).expect("applies");
    let reward = EmissionSchedule::block_reward_atomic(4);
    // In: the coinbase the node derived is exactly public numbers.
    assert_eq!(applied.coinbase_amount + applied.width_penalty, reward + fees);
    // Out: `owed` is the city counter's rise (public, D-54), `fee` is the miner's.
    assert_eq!(s.cities().unwrap().demurrage_in(city).unwrap() - before, owed);
    // The tree gained leaves for the notes, and no leaf's amount is read for any of that.
    // Two notes per payment of either shape, plus at most the one matured coinbase note (whose amount is the public number above).
    let extra = applied.leaves_appended - 2 * (payments.len() + 1);
    assert!(extra <= 1, "{extra}");
}
