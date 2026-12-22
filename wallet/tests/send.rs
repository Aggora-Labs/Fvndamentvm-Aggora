//! Story 3.3a: build and prove a payment, into a file. ⭐ Story 24.7a: the payment is the pair-key payment (D-848, D-904): 751 B with one input, 1,551 B when it is the
//! first to its recipient (the 800 B handshake trailer), proved by the pinned `agc_prover`, and checked against the node's own check AS A LIBRARY
//! (`pair_pay::verify_wire`, the same code the node's validator runs) under the PINNED key — never over a network.
//! ⛔ Nothing here submits.
//!
//! These tests need the pinned PLONK assets (`circuits/plonk/cmd/agc_prover/install.sh` makes them into
//! `target/plonk-assets/`, about 15 s the first time).
mod common; // the pinned PLONK assets

mod send {
    use super::common;
    use phase1_math::{owed, KTable};
    use std::cell::RefCell;
    use std::sync::OnceLock;
    use wallet::hash::{Field, Hasher};
    use wallet::keys::Keys;
    use wallet::note::Note;
    use wallet::pair::{change_tag, open_change, open_recipient, recipient_tag, PairKey, PairKeys, PairOutput};
    use wallet::pair_state::Payer;
    use wallet::plonk::pay::{self, verify_wire, WIRE_LEN, WIRE_LEN_FIRST};
    use wallet::plonk::prover::{PlonkProof, PlonkProve, Witness};
    use wallet::send::*;

    const EPOCH: u32 = 15;
    const AGE: u32 = 12;
    const COIN: u64 = 1_000_000_000;

    /// A sparse depth-40 tree, built from the registry's node tag the way Story 2.5's node builds it.
    struct Tree {
        zero: Vec<Field>,
        nodes: std::collections::HashMap<(usize, u64), Field>,
    }

    fn node(h: &mut Hasher, l: &Field, r: &Field) -> Field {
        h.sponge(&[wallet::hash::tag("AGC/v1/node"), *l, *r]).unwrap()
    }

    impl Tree {
        fn new(h: &mut Hasher) -> Tree {
            let mut zero = vec![[0u8; 32]];
            for l in 0..TREE_DEPTH {
                let z = zero[l];
                zero.push(node(h, &z, &z));
            }
            Tree { zero, nodes: Default::default() }
        }
        fn get(&self, level: usize, i: u64) -> Field {
            self.nodes.get(&(level, i)).copied().unwrap_or(self.zero[level])
        }
        fn insert(&mut self, h: &mut Hasher, index: u64, leaf: Field) {
            let (mut i, mut cur) = (index, leaf);
            self.nodes.insert((0, i), cur);
            for level in 0..TREE_DEPTH {
                let sib = self.get(level, i ^ 1);
                cur = if i & 1 == 1 { node(h, &sib, &cur) } else { node(h, &cur, &sib) };
                i >>= 1;
                self.nodes.insert((level + 1, i), cur);
            }
        }
        fn membership(&self, index: u64) -> Membership {
            let mut i = index;
            let path = (0..TREE_DEPTH)
                .map(|l| {
                    let s = self.get(l, i ^ 1);
                    i >>= 1;
                    s
                })
                .collect();
            Membership { root: self.get(TREE_DEPTH, 0), index, path }
        }
    }

    fn note_for(h: &mut Hasher, keys: &Keys, amount: u64, stamp: u32, seed: u8) -> Note {
        Note::new(h, keys.address().pk, amount, [seed; 32].map(|b| b & 0x0f), stamp).unwrap()
    }

    struct World {
        h: Hasher,
        alice: Keys,
        bob: Keys,
        notes: Vec<Note>,
        tree: Tree,
    }

    fn world(spec: &[(u64, u32)]) -> World {
        world_at(spec, 1000)
    }

    /// `world`, with the first note at leaf `base` (and the rest 7 leaves apart): D-227's edges above 2^32.
    fn world_at(spec: &[(u64, u32)], base: u64) -> World {
        let mut h = Hasher::new().unwrap();
        let (_, alice) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
        let (_, bob) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
        let mut tree = Tree::new(&mut h);
        let mut notes = Vec::new();
        for (i, (amount, stamp)) in spec.iter().enumerate() {
            let mut n = note_for(&mut h, &alice, *amount, *stamp, i as u8 + 1);
            let idx = base + 7 * i as u64;
            n.leaf_index = Some(idx);
            tree.insert(&mut h, idx, n.commitment);
            notes.push(n);
        }
        // Other people's notes, so the path is not a chain of empty hashes.
        for j in 0..4u64 {
            let mut leaf = [0u8; 32];
            leaf[31] = 200 + j as u8;
            tree.insert(&mut h, 5000 + 3 * j, leaf);
        }
        World { h, alice, bob, notes, tree }
    }

    /// The real pinned prover, shared.
    fn prover() -> &'static wallet::plonk::prover::PinnedProver {
        static P: OnceLock<wallet::plonk::prover::PinnedProver> = OnceLock::new();
        P.get_or_init(common::prover)
    }

    /// The pinned key, checked against `toolchain/pins.env` (DW-813: the caller pins, the verifier does not).
    fn pinned_vk() -> agc_plonk_verifier::VerifyingKey {
        let bytes = std::fs::read(common::assets().join("agc_payment.vk")).unwrap();
        let vk = agc_plonk_verifier::VerifyingKey::from_bytes(&bytes).unwrap();
        assert_eq!(vk.fingerprint().iter().map(|b| format!("{b:02x}")).collect::<String>(), common::pins().vk);
        vk
    }

    struct Fixture {
        built: BuiltPayment,
        spent: Note,
        /// Alice's change secret (the sender's half of the scan), and Bob's receiving keys and note key (the recipient's half).
        alice_change: [u8; 32],
        bob_keys: PairKeys,
        bob_pk: Field,
    }

    /// One real payment, proved once and examined by several tests. A fresh `Payer` holds no pair with Bob, so it is a FIRST payment: 1,551 B.
    fn fixture() -> &'static Fixture {
        static F: OnceLock<Fixture> = OnceLock::new();
        F.get_or_init(|| {
            let mut w = world(&[(900 * COIN, 3), (1_000 * COIN, 3)]);
            let built = {
                let (alice, notes) = (&w.alice, w.notes.clone());
                let tree = &w.tree;
                let look = |n: &Note| n.leaf_index.map(|i| tree.membership(i));
                let req = PaymentRequest { recipient: w.bob.pair_address().clone(), amount: 400 * COIN, city: 12345, epoch: EPOCH };
                // ⭐ Story 22.3: the wallet's own choice of slot is random, and this fixture's tests read the recipient in slot 0 and the change in slot 1, so the slot is pinned
                // through the seam. `story_22_3_a_real_payment_with_the_change_in_slot_0_is_accepted_by_the_nodes_check` below holds the other order.
                build_payment_in_slot(&mut w.h, alice, &mut Payer::new(), &notes, &[], &look, &req, prover(), 0).expect("a payment is built")
            };
            let spent = w.notes[built.selection.index].clone();
            Fixture { built, spent, alice_change: *w.alice.pair_keys().change_secret(), bob_keys: w.bob.pair_keys().clone(), bob_pk: w.bob.address().pk }
        })
    }

    fn u16le(b: &[u8]) -> u32 {
        u32::from(u16::from_le_bytes(b.try_into().unwrap()))
    }

    /// The output the wire carries at these offsets, read from the bytes alone.
    fn output_at(wire: &[u8], commitment: usize, ciphertext: usize, tag: usize) -> PairOutput {
        PairOutput {
            commitment: wire[commitment..commitment + 32].try_into().unwrap(),
            ciphertext: wire[ciphertext..ciphertext + 40].try_into().unwrap(),
            tag: wire[tag..tag + 4].try_into().unwrap(),
        }
    }

    // ---- the story's acceptance criteria ------------------------------------------------------------------------------

    /// The end to end: a payment built with the pinned prover, serialised to the pair-key layout (1,551 B for a first payment, measured),
    /// accepted by the verifier under the PINNED key for the 10 public inputs in the order of `circuits/plonk/README.md`, and found by its recipient
    /// (through the handshake trailer) and by its sender (through the change secret).
    #[test]
    fn send_builds_a_1551_byte_first_payment_the_nodes_check_accepts_and_both_parties_read() {
        let f = fixture();
        let b = &f.built;
        let vk = pinned_vk();
        assert_eq!(b.wire.len(), 1_551, "measured, not assumed: 751 B and the 800 B handshake trailer");
        assert_eq!(b.wire.len(), WIRE_LEN_FIRST);
        assert_eq!(WIRE_LEN, 751);
        assert_eq!(wire_size(), 751, "the smallest payment is a repeat payment with one input");
        assert_eq!(pay::OFF_TRAILER, pay::STATEMENT_LEN);
        assert_eq!(b.wire.len() - pay::OFF_TRAILER - 800, 512, "the proof is the last 512 B");
        // The layout, parsed independently of the builder.
        let s = &b.statement;
        let wire = &b.wire[..];
        assert_eq!(&wire[pay::OFF_ROOT..pay::OFF_ROOT + 32], &s.root);
        assert_eq!(&wire[WIRE_NULLIFIER], &s.nullifier);
        assert_eq!(&wire[pay::OFF_OUT0..pay::OFF_OUT0 + 32], &s.out0.commitment);
        assert_eq!(&wire[pay::OFF_OUT1..pay::OFF_OUT1 + 32], &s.out1.commitment);
        assert_eq!(u32::from_le_bytes(wire[pay::OFF_EPOCH..pay::OFF_EPOCH + 4].try_into().unwrap()), EPOCH);
        assert_eq!(u16le(&wire[pay::OFF_CITY..pay::OFF_CITY + 2]), 12345);
        assert_eq!(u64::from_le_bytes(wire[pay::OFF_FEE..pay::OFF_FEE + 8].try_into().unwrap()), s.fee);
        assert_eq!(u64::from_le_bytes(wire[pay::OFF_OWED..pay::OFF_OWED + 8].try_into().unwrap()), s.owed);
        assert_eq!(wire[pay::OFF_FLAG], 1, "a first payment carries its handshake trailer");
        assert_eq!(&wire[pay::OFF_CT0..pay::OFF_CT0 + 40], &s.out0.ciphertext);
        assert_eq!(&wire[pay::OFF_TAG0..pay::OFF_TAG0 + 4], &s.out0.tag);
        assert_eq!(&wire[pay::OFF_CT1..pay::OFF_CT1 + 40], &s.out1.ciphertext);
        assert_eq!(&wire[pay::OFF_TAG1..pay::OFF_TAG1 + 4], &s.out1.tag);
        assert_eq!(s.trailer.as_ref().map(|t| &t[..]), Some(&wire[pay::OFF_TRAILER..pay::OFF_TRAILER + 800]));
        assert_eq!((pay::OFF_OUT0, pay::OFF_OUT1, pay::OFF_EPOCH, pay::OFF_CITY, pay::OFF_FEE, pay::OFF_OWED), (64, 96, 128, 132, 134, 142));
        assert_eq!((pay::OFF_FLAG, pay::OFF_CT0, pay::OFF_TAG0, pay::OFF_CT1, pay::OFF_TAG1, pay::OFF_TRAILER), (150, 151, 191, 195, 235, 239));
        // The node-side check as a library accepts it, under the pinned key, for the 10 inputs built from the bytes.
        let got = verify_wire(&vk, &b.wire).expect("the node's check accepts the payment");
        assert_eq!(got.words(), s.words(), "the statement a node rebuilds from the bytes is the one proved");
        assert_eq!(agc_plonk_verifier::verify(&vk, &b.wire[b.wire.len() - 512..], &s.words().unwrap()), Ok(()));
        // Its notes: the recipient accepts the trailer and opens slot 0 as the pair's payment 0; the sender opens slot 1 as its change. The commitment is what authenticates.
        let mut h = Hasher::new().unwrap();
        let (o0, o1) = (output_at(wire, pay::OFF_OUT0, pay::OFF_CT0, pay::OFF_TAG0), output_at(wire, pay::OFF_OUT1, pay::OFF_CT1, pay::OFF_TAG1));
        let pair_key: PairKey = f.bob_keys.accept(&wire[pay::OFF_TRAILER..pay::OFF_TRAILER + 800]).expect("a trailer made for Bob");
        assert_eq!(o0.tag, recipient_tag(&pair_key, 0), "the first payment of a pair is counter 0");
        let to = open_recipient(&mut h, &pair_key, 0, &f.bob_pk, &o0, EPOCH).unwrap().expect("Bob opens the recipient output");
        assert_eq!((to.value, to.r), (400 * COIN, b.recipient_r));
        assert!(open_recipient(&mut h, &pair_key, 0, &f.bob_pk, &o1, EPOCH).unwrap().is_none(), "the change is not Bob's");
        assert_eq!(o1.tag, change_tag(&f.alice_change, &o1.commitment));
        let chg = open_change(&mut h, &f.alice_change, &f.spent.pk, &o1, EPOCH).unwrap().expect("Alice opens her change");
        assert_eq!((chg.value, chg.r), (b.change_note.amount, b.change_r));
        assert!(open_change(&mut h, &f.alice_change, &f.spent.pk, &o0, EPOCH).unwrap().is_none(), "the recipient output is not Alice's change");
        assert_eq!((b.recipient_commitment, b.change_commitment), (o0.commitment, o1.commitment), "the main output is slot 0, the change slot 1");
    }

    /// ⭐ **Story 22.3 (D-837 item 2, D-910 section 2 item 3): the other order, REAL: a first payment with the change in slot 0 and the recipient's output in slot 1,
    /// proved by the pinned prover, accepted by the node's check under the pinned key, and found by both parties.** The trailer rides on slot 0, which is now the CHANGE
    /// output; the recipient still finds the handshake in it and its note in slot 1, and the sender finds its change in slot 0.
    #[test]
    fn story_22_3_a_real_payment_with_the_change_in_slot_0_is_accepted_by_the_nodes_check() {
        let mut w = world(&[(900 * COIN, 3), (1_000 * COIN, 3)]);
        let (alice, notes) = (&w.alice, w.notes.clone());
        let tree = &w.tree;
        let look = |n: &Note| n.leaf_index.map(|i| tree.membership(i));
        let req = PaymentRequest { recipient: w.bob.pair_address().clone(), amount: 400 * COIN, city: 12345, epoch: EPOCH };
        let b = build_payment_in_slot(&mut w.h, alice, &mut Payer::new(), &notes, &[], &look, &req, prover(), 1).expect("a payment is built");
        let s = &b.statement;
        assert_eq!(b.wire.len(), WIRE_LEN_FIRST);
        assert_eq!((s.out1.commitment, s.out0.commitment), (b.recipient_commitment, b.change_commitment), "the recipient is in slot 1 and the change in slot 0");
        let vk = pinned_vk();
        let got = verify_wire(&vk, &b.wire).expect("the node's check accepts the payment with the change in slot 0");
        assert_eq!(got.words(), s.words(), "the statement a node rebuilds from the bytes is the one proved");
        assert_eq!(agc_plonk_verifier::verify(&vk, &b.wire[b.wire.len() - 512..], &s.words().unwrap()), Ok(()));
        // The trailer is the payment's: slot 0 (the change) carries it in the digest, and the recipient, in slot 1, still finds the handshake and its note.
        let mut h = Hasher::new().unwrap();
        let trailer = &b.wire[pay::OFF_TRAILER..pay::OFF_TRAILER + 800];
        let bob_keys = w.bob.pair_keys();
        let pair_key: PairKey = bob_keys.accept(trailer).expect("a trailer made for Bob");
        let bob_pk = w.bob.address().pk;
        let to = open_recipient(&mut h, &pair_key, 0, &bob_pk, &s.out1, EPOCH).unwrap().expect("Bob opens the recipient output in slot 1");
        assert_eq!((to.value, to.r), (400 * COIN, b.recipient_r));
        assert_eq!(s.out1.tag, recipient_tag(&pair_key, 0));
        assert!(open_recipient(&mut h, &pair_key, 0, &bob_pk, &s.out0, EPOCH).unwrap().is_none(), "the change in slot 0 is not Bob's");
        let mine = *w.alice.pair_keys().change_secret();
        assert_eq!(s.out0.tag, change_tag(&mine, &s.out0.commitment));
        let chg = open_change(&mut h, &mine, &w.notes[b.selection.index].pk, &s.out0, EPOCH).unwrap().expect("Alice opens her change in slot 0");
        assert_eq!((chg.value, chg.r), (b.change_note.amount, b.change_r));
        assert!(open_change(&mut h, &mine, &w.notes[b.selection.index].pk, &s.out1, EPOCH).unwrap().is_none(), "the recipient output is not Alice's change");
    }

    /// ⭐ **Story 18.6 (DR-11), I/O row C1: an exact-change payment seals its zero-value change to a throwaway key, not to the wallet's own.** The note covers
    /// the amount and the fee to the unit, so the change is 0. The sender's own change secret does NOT open the change output (a key nobody holds does), where a
    /// payment with a change above 0 (the fixture's) IS opened by it: that is the negative control, so the assertion can fail. The commitment still binds the
    /// spender's key, only the key-exchange half is thrown away (DW-2101).
    #[test]
    fn an_exact_change_payment_seals_its_zero_value_change_to_a_throwaway_key() {
        let f = fixture();
        let fee = fee_for_size(WIRE_LEN_FIRST);
        // age 0 (stamp = epoch): owed 0, so the note is exactly amount + fee.
        let mut w = world(&[(COIN + fee, EPOCH)]);
        let (alice, notes) = (&w.alice, w.notes.clone());
        let tree = &w.tree;
        let look = |n: &Note| n.leaf_index.map(|i| tree.membership(i));
        let req = PaymentRequest { recipient: w.bob.pair_address().clone(), amount: COIN, city: 1, epoch: EPOCH };
        // The slot is pinned (Story 22.3): the check below reads the change at slot 1.
        let built = build_payment_in_slot(&mut w.h, alice, &mut Payer::new(), &notes, &[], &look, &req, prover(), 0).expect("an exact-change payment is built");
        assert_eq!(built.change_note.amount, 0, "the change is exactly zero");
        let mut h = Hasher::new().unwrap();
        let mine = *w.alice.pair_keys().change_secret();
        let got = open_change(&mut h, &mine, &notes[0].pk, &built.statement.out1, EPOCH).unwrap();
        assert!(got.is_none(), "the zero change is not the wallet's to find: {got:?}");
        // Negative control: a change above 0 IS sealed to the wallet's own change secret.
        let chg = open_change(&mut h, &f.alice_change, &f.spent.pk, &f.built.statement.out1, EPOCH).unwrap();
        assert!(chg.is_some(), "a change above 0 is found by its owner");
    }

    /// A flipped bit ANYWHERE in the 1,551 B is refused by the node's check, and the refusal names the check. A bit in a field the reader itself bounds (a field element's
    /// top byte, the city, the flag) may be refused by that bound before the proof is looked at; every other bit is refused by the PLONK verifier.
    #[test]
    fn send_a_flipped_bit_anywhere_in_the_1551_bytes_is_refused_by_a_named_check() {
        let f = fixture();
        let vk = pinned_vk();
        assert!(verify_wire(&vk, &f.built.wire).is_ok());
        // (name, range, the reader may refuse it before the proof)
        let fields: [(&str, std::ops::Range<usize>, bool); 15] = [
            ("root", pay::OFF_ROOT..pay::OFF_ROOT + 32, true),
            ("nullifier", pay::OFF_NULLIFIER..pay::OFF_NULLIFIER + 32, true),
            ("out0", pay::OFF_OUT0..pay::OFF_OUT0 + 32, true),
            ("out1", pay::OFF_OUT1..pay::OFF_OUT1 + 32, true),
            ("epoch", pay::OFF_EPOCH..pay::OFF_EPOCH + 4, false),
            ("city", pay::OFF_CITY..pay::OFF_CITY + 2, true),
            ("fee", pay::OFF_FEE..pay::OFF_FEE + 8, false),
            ("owed", pay::OFF_OWED..pay::OFF_OWED + 8, false),
            ("flag", pay::OFF_FLAG..pay::OFF_FLAG + 1, true),
            ("ct0", pay::OFF_CT0..pay::OFF_CT0 + 40, false),
            ("tag0", pay::OFF_TAG0..pay::OFF_TAG0 + 4, false),
            ("ct1", pay::OFF_CT1..pay::OFF_CT1 + 40, false),
            ("tag1", pay::OFF_TAG1..pay::OFF_TAG1 + 4, false),
            ("trailer", pay::OFF_TRAILER..pay::OFF_TRAILER + 800, false),
            ("proof", pay::OFF_TRAILER + 800..WIRE_LEN_FIRST, false),
        ];
        let before_proof = ["ReservedRange:", "NonCanonicalField:", "CityNotOnRoster:", "BadFlag:", "Length:"];
        let mut covered = 0;
        for (name, r, reader_bound) in fields {
            for byte in r.clone() {
                for bit in 0..8 {
                    let mut bad = f.built.wire.clone();
                    bad[byte] ^= 1 << bit;
                    let e = verify_wire(&vk, &bad).expect_err(&format!("{name} byte {byte} bit {bit} was accepted"));
                    let m = e.to_string();
                    let by_the_proof = m.starts_with("Proof: the PLONK verifier refuses it (") && m.len() > 45;
                    let by_the_reader = reader_bound && before_proof.iter().any(|p| m.starts_with(p));
                    assert!(by_the_proof || by_the_reader, "{name}: the refusal does not name a check: {m}");
                    covered += 1;
                }
            }
        }
        assert_eq!(covered, 1_551 * 8);
        // A wrong length is refused by its own name, whatever the flag says.
        for n in [0usize, 750, 752, 778, 793, 1_550, 1_552, 6_920] {
            let e = verify_wire(&vk, &vec![0u8; n]).unwrap_err();
            assert!(e.to_string().starts_with("Length:"), "{n}: {e}");
        }
    }

    #[test]
    fn send_charges_the_per_byte_fee_from_the_spent_note_and_conserves_value() {
        let f = fixture();
        let s = &f.built.statement;
        assert_eq!(s.fee, 1_551 * 894, "the fee floor is per byte of THIS payment's length: a first payment pays for its trailer");
        assert_eq!(s.fee, fee_for_size(f.built.wire.len()));
        // amount = v + change + owed + fee, over the integers.
        assert_eq!(u128::from(f.spent.amount), u128::from(400 * COIN) + u128::from(f.built.change_note.amount) + u128::from(s.owed) + u128::from(s.fee));
        // The smaller covering note (900) was spent, not the larger one: the policy's second clause.
        assert_eq!(f.spent.amount, 900 * COIN);
    }

    #[test]
    fn send_owed_is_the_integer_phase1_math_computes_independently() {
        let f = fixture();
        // Recomputed here from the crate against the frozen file's table (never a table built a second way).
        let table = KTable::frozen();
        let want = owed(u128::from(f.spent.amount), table.k(AGE));
        assert_eq!(u128::from(f.built.statement.owed), want);
        // The age is private (Story 24.7a): the statement has no `k` and no age, only the `owed` they give, and the selection holds the age.
        assert_eq!(f.built.selection.age, AGE);
        assert!(f.built.statement.owed > 0);
    }

    #[test]
    fn send_gives_each_output_a_fresh_blinding_factor_never_the_spent_notes() {
        let f = fixture();
        let b = &f.built;
        assert_ne!(b.recipient_r, b.change_r);
        assert_ne!(b.recipient_r, f.spent.r);
        assert_ne!(b.change_r, f.spent.r);
        assert_ne!(b.change_note.commitment, f.spent.commitment, "a change note must never reproduce a spent commitment (U-3)");
        assert_eq!(b.change_note.r, b.change_r);
        // The change note the wallet keeps must open to the commitment it published, or it can never be spent.
        let mut h = Hasher::new().unwrap();
        assert!(b.change_note.verify(&mut h).unwrap(), "the kept change note does not open to its own commitment");
        assert_eq!(b.change_note.commitment, b.statement.out1.commitment, "the change is slot 1");
        assert_eq!(b.change_note.commitment, b.change_commitment);
        assert_eq!(b.statement.out0.commitment, b.recipient_commitment, "the payment is slot 0");
        assert_eq!((b.change_note.pk, b.change_note.stamp), (f.spent.pk, EPOCH));
    }

    #[test]
    fn send_writes_the_finished_payment_to_a_file_and_nothing_else() {
        let f = fixture();
        let p = std::env::temp_dir().join(format!("agc-send-test-{}.agcpay", std::process::id()));
        f.built.write_to(&p).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), f.built.wire);
        std::fs::remove_file(&p).unwrap();
    }

    /// Story 3.3b: the outbox read by `submit` is the file 3.3a writes. A REAL payment's bytes reach the transport
    /// exactly, and `confirm` records THIS payment's nullifier, so `send::WIRE_NULLIFIER` (what `submit` reads) is pinned to
    /// `build_payment`'s layout by a test, not by a comment.
    #[test]
    fn send_a_written_payment_submits_its_exact_bytes_and_confirm_spends_its_nullifier() {
        use wallet::keys::Address;
        use wallet::store::{Kdf, Store};
        use wallet::submit::{confirm, submit, Confirmation, Transport, TransportError};
        struct Stub(RefCell<Vec<Vec<u8>>>);
        impl Transport for Stub {
            fn submit(&self, wire: &[u8]) -> Result<(), TransportError> {
                self.0.borrow_mut().push(wire.to_vec());
                Ok(())
            }
            fn is_included(&self, wire: &[u8]) -> Result<bool, TransportError> {
                Ok(self.0.borrow().iter().any(|w| w == wire))
            }
        }
        let f = fixture();
        assert_eq!(f.built.wire.len(), WIRE_LEN_FIRST);
        let d = std::env::temp_dir().join(format!("agc-send-submit-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let pay = d.join("pay.agcpay");
        f.built.write_to(&pay).unwrap();
        let addr = Address { pk: [1u8; 32], pk_d: [2u8; 32] };
        let mut store = Store::create(&d.join("w.agcw"), "pw", Kdf::TESTING, &[7u8; 16], agc_constants::Network::MainNet, &addr, true).unwrap();
        let t = Stub(RefCell::new(Vec::new()));
        submit(&pay, &t, None).unwrap();
        assert_eq!(t.0.borrow().as_slice(), &[f.built.wire.clone()]);
        // Story 21.9: the wallet's own scan reads the block that carries the payment: its two output commitments are leaves of it and its nullifier is
        // listed. The match is made on the REAL wire bytes, so the output offsets are pinned to `build_payment`'s layout here. Then 1,440 blocks more.
        let spend = wallet::store::Spend { commitment: [0x3C; 32], nullifier: f.built.nullifier };
        let mut watch = wallet::inclusion::PaymentWatch::default();
        assert!(watch.add(&f.built.wire, &pay));
        let leaves = [f.built.statement.out0.commitment, f.built.statement.out1.commitment];
        let matches = watch.match_block(0, &leaves, &[f.built.nullifier]);
        let mut hasher = Hasher::new().unwrap();
        let tree = wallet::store::TreeBlock { hasher: &mut hasher, first_index: 0, leaves: &leaves, genesis_leaf: None };
        store.apply_scanned_block_matching(1, &[1; 32], &[], Some(tree), &[spend], &matches, "").unwrap();
        store.set_last_scanned_height(1_441).unwrap();
        store.mark_tree_verified().unwrap();
        assert_eq!(confirm(&pay, &t, &mut store).unwrap(), Confirmation::Included);
        let hex: String = f.built.nullifier.iter().map(|x| format!("{x:02x}")).collect();
        assert_eq!(store.spent_nullifiers().iter().collect::<Vec<_>>(), vec![&hex]);
        assert!(!pay.exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn send_the_roster_size_and_the_fee_price_are_the_models() {
        assert_eq!(ROSTER_SIZE as usize, phase1_math::CITY_COUNT);
        assert_eq!(phase1_math::FEE_PRICE_PER_BYTE, 894, "D-25: 894 a byte, so 751 B pay 671,394 and a first payment's 1,551 B pay 1,386,594");
    }

    // ---- refusals, BEFORE any proving work ----------------------------------------------------------------------------

    /// A prover that fails the test if it is ever asked to prove.
    struct NeverProve;
    impl PlonkProve for NeverProve {
        fn prove(&self, _: &Witness) -> Result<PlonkProof, SendError> {
            panic!("proving work was started; the build should have been refused first")
        }
    }

    #[test]
    fn send_refuses_a_note_too_small_before_any_proving_and_names_the_shortfall() {
        let mut w = world(&[(100 * COIN, 3)]);
        let (alice, notes) = (&w.alice, w.notes.clone());
        let tree = &w.tree;
        let look = |n: &Note| n.leaf_index.map(|i| tree.membership(i));
        let req = PaymentRequest { recipient: w.bob.pair_address().clone(), amount: 100 * COIN, city: 1, epoch: EPOCH };
        let err = build_payment(&mut w.h, alice, &mut Payer::new(), &notes, &[], &look, &req, &NeverProve).unwrap_err();
        match err {
            SendError::Insufficient { shortfall, needed, closest_covers, fee } => {
                assert_eq!(closest_covers, u128::from(100 * COIN));
                assert_eq!(fee, 1_551 * 894, "a fresh payer's first payment");
                let o = owed(u128::from(100 * COIN), KTable::frozen().k(AGE));
                assert_eq!(needed, u128::from(100 * COIN) + o + u128::from(fee));
                assert_eq!(shortfall, needed - closest_covers);
                assert!(shortfall > 0);
            }
            other => panic!("{other}"),
        }
        assert!(SendError::Insufficient { shortfall: 7, needed: 9, closest_covers: 2, fee: 1 }.to_string().contains("Short by 7"));
    }

    #[test]
    fn send_refuses_no_notes_a_zero_amount_a_foreign_city_a_note_that_is_not_ours_and_one_from_the_future() {
        let mut w = world(&[(100 * COIN, 3)]);
        let (alice, notes) = (&w.alice, w.notes.clone());
        let tree = &w.tree;
        let look = |n: &Note| n.leaf_index.map(|i| tree.membership(i));
        let mut req = PaymentRequest { recipient: w.bob.pair_address().clone(), amount: COIN, city: 1, epoch: EPOCH };
        let none = build_payment(&mut w.h, alice, &mut Payer::new(), &[], &[], &look, &req, &NeverProve);
        assert!(matches!(none, Err(SendError::Insufficient { .. })));
        req.amount = 0;
        assert!(matches!(build_payment(&mut w.h, alice, &mut Payer::new(), &notes, &[], &look, &req, &NeverProve), Err(SendError::ZeroAmount)));
        req.amount = COIN;
        req.city = ROSTER_SIZE;
        assert!(matches!(build_payment(&mut w.h, alice, &mut Payer::new(), &notes, &[], &look, &req, &NeverProve), Err(SendError::CityNotOnRoster(_))));
        req.city = ROSTER_SIZE - 1;
        // Bob's keys do not own Alice's note.
        assert!(matches!(build_payment(&mut w.h, alice, &mut Payer::new(), &[], &[], &look, &req, &NeverProve), Err(SendError::Insufficient { .. })));
        assert!(matches!(build_payment(&mut w.h, &w.bob, &mut Payer::new(), &notes, &[], &look, &req, &NeverProve), Err(SendError::NotMyNote)));
        // A note stamped after today.
        let future = vec![note_for(&mut w.h, &w.alice, 100 * COIN, EPOCH + 1, 9)];
        assert!(matches!(build_payment(&mut w.h, &w.alice, &mut Payer::new(), &future, &[], &look, &req, &NeverProve), Err(SendError::NoteFromTheFuture { .. })));
    }

    /// D-227 (Story 13.11): the wallet proves and the pinned key verifies a spend of a note at a leaf past `u32`.
    fn spends_at_leaf(base: u64) {
        let mut w = world_at(&[(900 * COIN, 3)], base);
        assert_eq!(w.notes[0].leaf_index, Some(base));
        let (alice, notes) = (&w.alice, w.notes.clone());
        let tree = &w.tree;
        let look = |n: &Note| n.leaf_index.map(|i| tree.membership(i));
        let req = PaymentRequest { recipient: w.bob.pair_address().clone(), amount: 400 * COIN, city: 12345, epoch: EPOCH };
        let built = build_payment(&mut w.h, alice, &mut Payer::new(), &notes, &[], &look, &req, prover()).expect("a payment is built");
        let vk = pinned_vk();
        verify_wire(&vk, &built.wire).unwrap_or_else(|e| panic!("leaf {base}: the node's check accepts the payment: {e}"));
    }

    #[test]
    fn a_note_at_index_2_pow_32_spends() {
        spends_at_leaf(1u64 << 32);
    }

    #[test]
    fn a_note_at_index_2_pow_32_plus_1_spends() {
        spends_at_leaf((1u64 << 32) + 1);
    }

    #[test]
    fn a_note_at_the_last_leaf_2_pow_40_minus_1_spends() {
        // Two notes would not both fit at the last leaf, so the world has one.
        spends_at_leaf((1u64 << 40) - 1);
    }

    #[test]
    fn the_tree_depth_is_40_and_a_depth_32_membership_is_refused() {
        assert_eq!(TREE_DEPTH, 40);
        let mut w = world(&[(900 * COIN, 3)]);
        let (alice, notes) = (&w.alice, w.notes.clone());
        let tree = &w.tree;
        let short = |n: &Note| {
            let mut m = n.leaf_index.map(|i| tree.membership(i))?;
            m.path.truncate(32);
            Some(m)
        };
        let req = PaymentRequest { recipient: w.bob.pair_address().clone(), amount: COIN, city: 1, epoch: EPOCH };
        assert!(matches!(build_payment(&mut w.h, alice, &mut Payer::new(), &notes, &[], &short, &req, &NeverProve), Err(SendError::BadMembership)));
    }

    #[test]
    fn send_refuses_a_membership_proof_that_does_not_lead_to_its_root_before_proving() {
        let mut w = world(&[(900 * COIN, 3)]);
        let (alice, notes) = (&w.alice, w.notes.clone());
        let tree = &w.tree;
        let wrong = |n: &Note| {
            let mut m = n.leaf_index.map(|i| tree.membership(i))?;
            m.path[3][31] ^= 1;
            Some(m)
        };
        let req = PaymentRequest { recipient: w.bob.pair_address().clone(), amount: COIN, city: 1, epoch: EPOCH };
        assert!(matches!(build_payment(&mut w.h, alice, &mut Payer::new(), &notes, &[], &wrong, &req, &NeverProve), Err(SendError::BadMembership)));
        let missing = |_: &Note| None;
        assert!(matches!(build_payment(&mut w.h, alice, &mut Payer::new(), &notes, &[], &missing, &req, &NeverProve), Err(SendError::BadMembership)));
    }

    // ---- note selection ----------------------------------------------------------------------------------------------

    #[test]
    fn send_selection_takes_the_smallest_covering_note_and_prefers_an_aged_note_to_one_received_this_epoch() {
        let mut h = Hasher::new().unwrap();
        let (_, a) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
        let fee = fee_for_size(wire_size());
        // age 0 (stamp = epoch) and small; age 12 and larger; age 12 and larger still.
        let notes = vec![
            note_for(&mut h, &a, 500 * COIN, EPOCH, 1),
            note_for(&mut h, &a, 2_000 * COIN, 3, 2),
            note_for(&mut h, &a, 900 * COIN, 3, 3),
        ];
        let s = select_note(&notes, EPOCH, 400 * COIN, fee).unwrap();
        assert_eq!(s.index, 2, "the smallest covering note of age >= 1, though a smaller age-0 note also covers");
        assert!(s.warning.is_none());
        // When only the age-0 note covers it, it is used, with a warning that names the privacy cost.
        let s = select_note(&notes[..1], EPOCH, 400 * COIN, fee).unwrap();
        assert_eq!((s.index, s.age, s.owed), (0, 0, 0));
        assert_eq!(s.warning.as_deref(), Some(AGE_ZERO_WARNING));
        // Story 24.7a (D-909): the age is not published any more, so the warning names the owed amount that is ("owed 0"), never "an age of 0".
        assert!(AGE_ZERO_WARNING.contains("publishes owed 0") && !AGE_ZERO_WARNING.contains("age of 0"));
    }

    // ---- what the builder checks of the prover's own reply ------------------------------------------------------------

    /// The real prover, then a corruption of what it returned.
    struct Tampered<F: Fn(&mut PlonkProof)>(F);
    impl<F: Fn(&mut PlonkProof)> PlonkProve for Tampered<F> {
        fn prove(&self, w: &Witness) -> Result<PlonkProof, SendError> {
            let mut p = prover().prove(w)?;
            (self.0)(&mut p);
            Ok(p)
        }
    }

    fn build_with(p: &dyn PlonkProve) -> Result<BuiltPayment, SendError> {
        let mut w = world(&[(900 * COIN, 3)]);
        let (alice, notes) = (&w.alice, w.notes.clone());
        let tree = &w.tree;
        let look = |n: &Note| n.leaf_index.map(|i| tree.membership(i));
        let req = PaymentRequest { recipient: w.bob.pair_address().clone(), amount: COIN, city: 1, epoch: EPOCH };
        build_payment(&mut w.h, alice, &mut Payer::new(), &notes, &[], &look, &req, p)
    }

    #[test]
    fn send_refuses_a_proof_whose_public_inputs_are_not_the_statement_built() {
        let _ = fixture();
        let err = build_with(&Tampered(|p: &mut PlonkProof| p.public_inputs[6][31] ^= 1)).unwrap_err();
        assert!(matches!(err, SendError::SelfCheck(ref m) if m.contains("public inputs")), "{err}");
    }

    #[test]
    fn send_refuses_a_well_formed_proof_the_pinned_key_does_not_accept() {
        // Another payment's proof: a real, canonical 512 B proof, returned for THIS statement, so only the verifier can refuse it.
        // (Taken from the committed corpus, a payment of another statement: this builder's own earlier proof can be valid for the very same statement.)
        let corpus = std::fs::read_to_string(common::repo().join("plonk-verifier/corpus/payments.txt")).unwrap();
        let hex = corpus.lines().find(|l| l.starts_with("payment valid ")).unwrap().split(' ').nth(2).unwrap().to_string();
        let wire: Vec<u8> = (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect();
        let other = wire[wire.len() - 512..].to_vec();
        // The builder takes its prover as a seam and checks the statement the proof carries; the PROOF is verified by `PinnedProver::prove` itself (it refuses a proof its own
        // verifier rejects: `plonk.rs::a_prover_whose_proof_the_verifier_refuses_is_refused_by_name_and_never_returned`). So a tampering seam is not stopped inside the builder,
        // and this test pins the other half: what such a seam would hand over is refused by the node's own check, under the pinned key, by name.
        let built = build_with(&Tampered(move |p: &mut PlonkProof| p.proof = other.clone().try_into().unwrap())).expect("the seam is trusted to have verified");
        let err = verify_wire(&pinned_vk(), &built.wire).expect_err("a well-formed proof of another statement is refused by the pinned key");
        assert!(format!("{err}").to_lowercase().contains("verif") || format!("{err}").contains("Opening") || format!("{err}").contains("Algebraic"), "{err}");
    }

    // ---- review patches ------------------------------------------------------------------------------------------------

    #[test]
    fn send_warns_when_it_spends_an_age_zero_note_and_stays_silent_for_an_aged_one() {
        let mut w = world(&[(900 * COIN, EPOCH)]);
        let (alice, notes) = (&w.alice, w.notes.clone());
        let tree = &w.tree;
        let look = |n: &Note| n.leaf_index.map(|i| tree.membership(i));
        let req = PaymentRequest { recipient: w.bob.pair_address().clone(), amount: COIN, city: 1, epoch: EPOCH };
        let b = build_payment(&mut w.h, alice, &mut Payer::new(), &notes, &[], &look, &req, prover()).unwrap();
        assert_eq!(b.selection.age, 0);
        assert_eq!(b.warnings, vec![AGE_ZERO_WARNING.to_string()]);
        assert!(fixture().built.warnings.is_empty(), "an aged note carries no warning");
    }

    #[test]
    fn send_refuses_a_too_old_note_but_one_bad_note_does_not_block_a_good_one() {
        let mut h = Hasher::new().unwrap();
        let (_, a) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
        let fee = fee_for_size(wire_size());
        let epoch = 70_000u32; // note stamped 3 is 69,997 epochs old, past the k tree's last age (MAX_AGE, 8,191: the age is a private witness now, no longer 2 bytes of the wire)
        let old = note_for(&mut h, &a, 900 * COIN, 3, 1);
        assert!(matches!(select_note(std::slice::from_ref(&old), epoch, COIN, fee), Err(SendError::TooOld(69_997))));
        let future = note_for(&mut h, &a, 900 * COIN, epoch + 1, 2);
        assert!(matches!(select_note(std::slice::from_ref(&future), epoch, COIN, fee), Err(SendError::NoteFromTheFuture { .. })));
        let good = note_for(&mut h, &a, 900 * COIN, epoch - 10, 3);
        let s = select_note(&[old, future, good], epoch, COIN, fee).unwrap();
        assert_eq!(s.index, 2);
        assert_eq!(s.age, 10);
    }

    #[test]
    fn send_names_the_shortfall_of_the_closest_note_not_of_the_largest() {
        let mut h = Hasher::new().unwrap();
        let (_, a) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
        let fee = fee_for_size(wire_size());
        let epoch = 200u32;
        // A large note 100 epochs old keeps less than a smaller note 1 epoch old.
        let old = note_for(&mut h, &a, 1_000 * COIN, 100, 1);
        let young = note_for(&mut h, &a, 900 * COIN, 199, 2);
        let t = KTable::frozen();
        let short = |n: &Note| u128::from(2_000 * COIN) + owed(u128::from(n.amount), t.k(epoch - n.stamp)) + u128::from(fee) - u128::from(n.amount);
        assert!(short(&young) < short(&old), "the fixture must make the smaller note the closer one");
        match select_note(&[old, young.clone()], epoch, 2_000 * COIN, fee).unwrap_err() {
            SendError::Insufficient { shortfall, closest_covers, .. } => {
                assert_eq!(closest_covers, u128::from(900 * COIN));
                assert_eq!(shortfall, short(&young));
            }
            other => panic!("{other}"),
        }
    }

    #[test]
    fn send_writes_the_file_private_and_atomically() {
        use std::os::unix::fs::PermissionsExt;
        let f = fixture();
        let dir = std::env::temp_dir().join(format!("agc-send-write-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("pay.agcpay");
        f.built.write_to(&p).unwrap();
        f.built.write_to(&p).unwrap(); // overwriting works
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no temp file left beside the payment");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
