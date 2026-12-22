//! Story 14.6, migrated by Story 24.7a: the note format, built, scanned and recovered from seed. The format under test is the PAIR-KEY format (D-848, D-901, D-904, D-907;
//! `docs/note-encryption.md`, "The pair-key format (D-848)"): a first payment carries an 800 B handshake trailer (a Grumpkin `epk` and an ML-KEM-512 ciphertext) and
//! from it payer and payee derive one pair key; each output has a 40 B ciphertext and a 4 B tag, under a key and a tag from a counter (the recipient's) or from the change
//! secret (the sender's change). The D-234 format this file tested (one `epk` a transaction, a 1-byte view tag, an index byte, `seal_tx`/`open_tx`) is gone.
//! `[CANDIDATE]`: nothing clears I-9. No prover is needed here. Story 24.7's own tests (`tests/story_24_7.rs`) hold the ML-KEM vectors, the address, the payee's counters
//! and the frozen known answers; this file keeps the structure of the old one: build, known formulas, scan, tamper, binding, no shared keystream, recovery from seed, hostile shapes.
use std::collections::HashSet;
use wallet::enc::{keystream, note_r, CT_LEN};
use wallet::hash::{Field, Hasher};
use wallet::keys::Keys;
use wallet::pair::{
    change_key, change_tag, combine, handshake, open_change, open_recipient, recipient_key, recipient_tag, seal_change, seal_recipient, PairAddress, PairKey, PairOutput, CHANGE_TAG_LEN,
    EK_LEN, EPK_LEN, KEM_CT_LEN, KEM_SS_LEN, RECIPIENT_TAG_LEN, TRAILER_LEN,
};
use wallet::pair_state::{FoundBy, PairTx, Payee, Payer, WINDOW};

const COIN: u64 = 1_000_000_000;
const EPOCH: u32 = 15;

fn seed(i: u8) -> [u8; 32] {
    [i.wrapping_mul(37).wrapping_add(11); 32]
}

fn who(h: &mut Hasher, i: u8) -> Keys {
    Keys::from_entropy(&seed(i), agc_constants::Network::MainNet, h).unwrap()
}

/// BLAKE2b-256 as the document writes it, computed here and not through the wallet.
fn b2(personal: &str, key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut p = blake2b_simd::Params::new();
    p.hash_length(32).personal(personal.as_bytes());
    if !key.is_empty() {
        p.key(key);
    }
    let mut st = p.to_state();
    for part in parts {
        st.update(part);
    }
    st.finalize().as_bytes().try_into().unwrap()
}

/// The keystream of a key, as the document writes it: the first 40 bytes of the 64 B keyed BLAKE2b "AGC_note_ks2" of the empty string.
fn stream(key: &[u8; 32]) -> Vec<u8> {
    blake2b_simd::Params::new().hash_length(64).personal(b"AGC_note_ks2").key(key).hash(b"").as_bytes()[..CT_LEN].to_vec()
}

fn xor(a: &[u8], b: &[u8]) -> Vec<u8> {
    a.iter().zip(b).map(|(x, y)| x ^ y).collect()
}

fn plain(value: u64, rseed: &[u8; 32]) -> Vec<u8> {
    [&value.to_le_bytes()[..], &rseed[..]].concat()
}

fn tx(trailer: Option<&[u8]>, outputs: Vec<PairOutput>) -> PairTx {
    PairTx { epoch: EPOCH, trailer: trailer.map(<[u8]>::to_vec), outputs }
}

// ---- (a) build ------------------------------------------------------------------------------------------------------------------------------

#[test]
fn a_first_payment_has_one_800_byte_trailer_a_40_byte_ciphertext_and_a_4_byte_tag_per_output() {
    let mut h = Hasher::new().unwrap();
    let (alice, bob) = (who(&mut h, 1), who(&mut h, 2));
    let hs = handshake(bob.pair_address()).unwrap();
    assert_eq!(hs.trailer.len(), 800);
    assert_eq!((EPK_LEN, KEM_CT_LEN, TRAILER_LEN, EK_LEN), (32, 768, 800, 800), "the trailer is the Grumpkin epk then the ML-KEM-512 ciphertext");
    assert_eq!((CT_LEN, RECIPIENT_TAG_LEN, CHANGE_TAG_LEN), (40, 4, 4), "both tags are the same width, or the width would say which output is the change");
    let to_bob = seal_recipient(&mut h, &hs.pair_key, 0, &bob.address().pk, 400 * COIN, &[1; 32], EPOCH).unwrap();
    let change = seal_change(&mut h, alice.pair_keys().change_secret(), &alice.address().pk, 100 * COIN, &[2; 32], EPOCH).unwrap();
    for o in [&to_bob, &change] {
        assert_eq!(o.ciphertext.len(), 40);
        assert_eq!(o.tag.len(), 4);
    }
    // The commitments are the notes' own (the circuit's), stamped with the epoch.
    assert_eq!(to_bob.commitment, h.note(&bob.address().pk, 400 * COIN, &note_r(&[1; 32]), EPOCH).unwrap());
    assert_eq!(change.commitment, h.note(&alice.address().pk, 100 * COIN, &note_r(&[2; 32]), EPOCH).unwrap());
    // An unusable key-exchange key, or an encapsulation key that fails FIPS 203's input check, is refused, not encrypted to.
    let mut bad = bob.pair_address().clone();
    bad.pk_d = [0xff; 32];
    assert!(handshake(&bad).is_err());
    let mut bad = bob.pair_address().clone();
    bad.ek = [0xff; EK_LEN];
    assert!(handshake(&bad).is_err());
}

#[test]
fn a_fresh_handshake_for_every_first_payment_so_no_two_share_an_epk_a_ciphertext_or_a_pair_key() {
    let mut h = Hasher::new().unwrap();
    let alice = who(&mut h, 1);
    let (mut epks, mut cts, mut keys) = (HashSet::new(), HashSet::new(), HashSet::new());
    for i in 0..40u8 {
        let hs = handshake(alice.pair_address()).unwrap();
        assert!(epks.insert(hs.trailer[..EPK_LEN].to_vec()), "an epk repeated at handshake {i}: the esk is not fresh");
        assert!(cts.insert(hs.trailer[EPK_LEN..].to_vec()), "an ML-KEM ciphertext repeated at handshake {i}: the randomness is not fresh");
        assert!(keys.insert(*hs.pair_key), "a pair key repeated at handshake {i}");
    }
}

// DW-819: a CHOSEN ephemeral secret exists only under the cargo feature `test-esk`. The two tests below need it, and a build without it must FAIL here, never skip
// them (a skipped known-answer test is the failure the gate must not have): ci.yml and the maintainers' local CI runner (not published) run this file with `--features test-esk`.
#[cfg(not(feature = "test-esk"))]
#[test]
fn the_esk_tests_need_the_test_esk_feature() {
    panic!("run this suite with `--features test-esk`: the formula and repeated-handshake tests choose an esk, and that entry point is not in a default build (DW-819)");
}

/// The format frozen at its formulas (the frozen BYTES are `story_24_7_known_answers`): under a chosen handshake, the pair key both sides derive, the tag, the key,
/// the keystream and the ciphertext of a recipient output and of a change output are each recomputed here from the document's formulas with BLAKE2b directly.
#[cfg(feature = "test-esk")]
#[test]
fn the_format_is_the_documented_formulas_under_a_chosen_handshake() {
    use wallet::pair::handshake_chosen;
    let mut h = Hasher::new().unwrap();
    let (alice, bob) = (who(&mut h, 1), who(&mut h, 2));
    let hs = handshake_chosen(bob.pair_address(), &[9u8; 64], &[7u8; 32]).unwrap();
    assert_eq!(*bob.pair_keys().accept(&hs.trailer).unwrap(), *hs.pair_key, "payer and payee derive one pair key");
    let rseed = [1u8; 32];
    let n = 3u64.to_le_bytes();
    let out = seal_recipient(&mut h, &hs.pair_key, 3, &bob.address().pk, 400 * COIN, &rseed, EPOCH).unwrap();
    assert_eq!(out.tag.to_vec(), b2("AGC_pair_tag", &[], &[&hs.pair_key[..], &n])[..4], "the tag is a hash of the pair key and the counter, not of the output");
    let key = b2("AGC_pair_key", &[], &[&hs.pair_key[..], &n, &out.commitment]);
    assert_eq!(*recipient_key(&hs.pair_key, 3, &out.commitment), key);
    assert_eq!(keystream(&key).to_vec(), stream(&key));
    assert_eq!(out.ciphertext.to_vec(), xor(&plain(400 * COIN, &rseed), &stream(&key)));
    assert_eq!(out.commitment, h.note(&bob.address().pk, 400 * COIN, &note_r(&rseed), EPOCH).unwrap());
    // The change: keyed by the change secret and bound to the commitment, with no counter.
    let cs = *alice.pair_keys().change_secret();
    let chg = seal_change(&mut h, &cs, &alice.address().pk, 100 * COIN, &[2; 32], EPOCH).unwrap();
    assert_eq!(chg.tag.to_vec(), b2("AGC_chg_tag", &cs, &[&chg.commitment])[..4]);
    let key = b2("AGC_chg_key", &cs, &[&chg.commitment]);
    assert_eq!(chg.ciphertext.to_vec(), xor(&plain(100 * COIN, &[2; 32]), &stream(&key)));
}

/// DW-822 / Story 16.2 (T2, statement 4), in this format: a REPEATED handshake choice to the same recipient gives an equal trailer, an equal pair key and so an equal tag at
/// one counter (it links the two payments), but NOT an equal keystream: the commitment is in the key, and two different notes have two different commitments.
#[cfg(feature = "test-esk")]
#[test]
fn a_repeated_handshake_choice_repeats_the_trailer_the_pair_key_and_the_tag_but_not_the_keystream() {
    use wallet::pair::handshake_chosen;
    let mut h = Hasher::new().unwrap();
    let bob = who(&mut h, 2);
    let a = handshake_chosen(bob.pair_address(), &[9u8; 64], &[7u8; 32]).unwrap();
    let b = handshake_chosen(bob.pair_address(), &[9u8; 64], &[7u8; 32]).unwrap();
    assert_eq!(a.trailer, b.trailer, "the same esk and randomness, the same trailer");
    assert_eq!(*a.pair_key, *b.pair_key);
    let o1 = seal_recipient(&mut h, &a.pair_key, 0, &bob.address().pk, 400 * COIN, &[1; 32], EPOCH).unwrap();
    let o2 = seal_recipient(&mut h, &b.pair_key, 0, &bob.address().pk, 7 * COIN, &[2; 32], EPOCH).unwrap();
    assert_eq!(o1.tag, o2.tag, "the tag does not depend on the commitment");
    assert_ne!(o1.commitment, o2.commitment, "two different notes");
    // The keystream is the ciphertext xor the plaintext (value LE || rseed), which the test knows.
    let ks1 = xor(&o1.ciphertext, &plain(400 * COIN, &[1; 32]));
    let ks2 = xor(&o2.ciphertext, &plain(7 * COIN, &[2; 32]));
    assert_ne!(ks1, ks2, "a repeated handshake choice must not repeat the keystream");
}

// ---- (b) scan -------------------------------------------------------------------------------------------------------------------------------

#[test]
fn the_recipient_and_the_sender_each_find_their_own_output_and_a_stranger_finds_none() {
    let mut h = Hasher::new().unwrap();
    let (alice, bob, eve) = (who(&mut h, 1), who(&mut h, 2), who(&mut h, 3));
    let hs = handshake(bob.pair_address()).unwrap();
    let to_bob = seal_recipient(&mut h, &hs.pair_key, 0, &bob.address().pk, 400 * COIN, &[1; 32], EPOCH).unwrap();
    let change = seal_change(&mut h, alice.pair_keys().change_secret(), &alice.address().pk, 100 * COIN, &[2; 32], EPOCH).unwrap();
    // Bob accepts the trailer, and finds the output of counter 0 by its tag and its commitment.
    let bob_key = bob.pair_keys().accept(&hs.trailer).unwrap();
    assert_eq!(*bob_key, *hs.pair_key);
    assert_eq!(to_bob.tag, recipient_tag(&bob_key, 0));
    let got = open_recipient(&mut h, &bob_key, 0, &bob.address().pk, &to_bob, EPOCH).unwrap().expect("Bob's output opens");
    assert_eq!(got.value, 400 * COIN);
    // The opened note is the note the commitment holds: r and rseed come back.
    assert_eq!(got.rseed, [1; 32]);
    assert_eq!(got.r, note_r(&[1; 32]));
    assert!(open_recipient(&mut h, &bob_key, 0, &bob.address().pk, &change, EPOCH).unwrap().is_none(), "the change is not Bob's");
    // Alice finds her change by the change secret alone: no handshake, no counter.
    let found = open_change(&mut h, alice.pair_keys().change_secret(), &alice.address().pk, &change, EPOCH).unwrap().expect("Alice's change opens");
    assert_eq!(found.value, 100 * COIN);
    assert_eq!(change.tag, change_tag(alice.pair_keys().change_secret(), &change.commitment));
    assert!(open_change(&mut h, alice.pair_keys().change_secret(), &alice.address().pk, &to_bob, EPOCH).unwrap().is_none(), "Bob's output is not Alice's change");
    // A stranger: a trailer made for Bob still gives Eve a key (ML-KEM's implicit rejection never fails), and it is not Bob's, so it watches another tag and opens nothing.
    let eve_key = eve.pair_keys().accept(&hs.trailer).unwrap();
    assert_ne!(*eve_key, *hs.pair_key);
    assert_ne!(to_bob.tag, recipient_tag(&eve_key, 0));
    for pk in [eve.address().pk, bob.address().pk] {
        assert!(open_recipient(&mut h, &eve_key, 0, &pk, &to_bob, EPOCH).unwrap().is_none());
        assert!(open_change(&mut h, eve.pair_keys().change_secret(), &pk, &change, EPOCH).unwrap().is_none());
        assert!(open_change(&mut h, eve.pair_keys().change_secret(), &pk, &to_bob, EPOCH).unwrap().is_none());
    }
    // Through the payee, which reads a block as a wallet's scan does: Bob finds one note, Alice one, Eve none.
    let block = [tx(Some(&hs.trailer), vec![to_bob.clone(), change.clone()])];
    let (mut pb, mut pa, mut pe) = (Payee::new(bob.pair_keys().clone()), Payee::new(alice.pair_keys().clone()), Payee::new(eve.pair_keys().clone()));
    let nb = pb.process_block(&mut h, &block, 1).unwrap();
    let na = pa.process_block(&mut h, &block, 1).unwrap();
    assert!(pe.process_block(&mut h, &block, 1).unwrap().is_empty());
    assert_eq!((nb.len(), nb[0].note.amount, nb[0].by), (1, 400 * COIN, FoundBy::Pair { pair: 0, counter: 0 }));
    assert_eq!((na.len(), na[0].note.amount, na[0].by), (1, 100 * COIN, FoundBy::Change));
}

/// The commitment comparison IS the authentication (there is no AEAD tag): every flipped ciphertext bit, every flipped commitment bit, every wrong counter and a wrong
/// epoch is a DROP through the authentication step alone (the tag bypassed), never a note, never a different note.
#[test]
fn every_flipped_ciphertext_bit_commitment_bit_and_wrong_counter_is_dropped_never_accepted() {
    let mut h = Hasher::new().unwrap();
    let (alice, bob) = (who(&mut h, 1), who(&mut h, 2));
    let hs = handshake(bob.pair_address()).unwrap();
    let pk = bob.address().pk;
    let good = seal_recipient(&mut h, &hs.pair_key, 0, &pk, 400 * COIN, &[1; 32], EPOCH).unwrap();
    assert!(open_recipient(&mut h, &hs.pair_key, 0, &pk, &good, EPOCH).unwrap().is_some());
    // 320 ciphertext bits.
    for bit in 0..CT_LEN * 8 {
        let mut o = good.clone();
        o.ciphertext[bit / 8] ^= 1 << (bit % 8);
        assert!(open_recipient(&mut h, &hs.pair_key, 0, &pk, &o, EPOCH).unwrap().is_none(), "ciphertext bit {bit}");
    }
    // 256 commitment bits (a changed commitment changes the key, so the plaintext is garbage; and the recomputed commitment never equals it).
    for bit in 0..256 {
        let mut o = good.clone();
        o.commitment[bit / 8] ^= 1 << (bit % 8);
        assert!(open_recipient(&mut h, &hs.pair_key, 0, &pk, &o, EPOCH).unwrap().is_none(), "commitment bit {bit}");
    }
    // Every other counter (0 is right): 255 wrong ones, and the next window's.
    for n in (1..=255u64).chain([WINDOW, WINDOW + 1, u64::MAX]) {
        assert!(open_recipient(&mut h, &hs.pair_key, n, &pk, &good, EPOCH).unwrap().is_none(), "counter {n}");
    }
    // The wrong epoch changes the recomputed commitment; another key's pk, and the output read as change, are dropped too.
    assert!(open_recipient(&mut h, &hs.pair_key, 0, &pk, &good, EPOCH + 1).unwrap().is_none());
    assert!(open_recipient(&mut h, &hs.pair_key, 0, &alice.address().pk, &good, EPOCH).unwrap().is_none());
    assert!(open_change(&mut h, bob.pair_keys().change_secret(), &pk, &good, EPOCH).unwrap().is_none());
    // The tag is the filter in front of that check, and a flipped tag no longer matches the pair's tag for the counter.
    let mut o = good.clone();
    o.tag[0] ^= 1;
    assert_ne!(o.tag, recipient_tag(&hs.pair_key, 0));
    // A flipped bit of the trailer is never Bob's pair key: every `epk` bit, and one bit of every ML-KEM ciphertext byte, either is refused or gives another key.
    let accept = |trailer: &[u8]| bob.pair_keys().accept(trailer);
    for bit in 0..EPK_LEN * 8 {
        let mut t = hs.trailer;
        t[bit / 8] ^= 1 << (bit % 8);
        if let Ok(k) = accept(&t) {
            assert_ne!(*k, *hs.pair_key, "epk bit {bit}");
        }
    }
    for i in 0..KEM_CT_LEN {
        let mut t = hs.trailer;
        t[EPK_LEN + i] ^= 1 << (i % 8);
        assert_ne!(*accept(&t).expect("a changed ML-KEM ciphertext still decapsulates (implicit rejection)"), *hs.pair_key, "kem byte {i}");
    }
    // And a swapped output order is never a note either: the counter, the commitment and the key bind the output.
    let second = seal_recipient(&mut h, &hs.pair_key, 1, &pk, 7 * COIN, &[2; 32], EPOCH).unwrap();
    assert!(open_recipient(&mut h, &hs.pair_key, 0, &pk, &second, EPOCH).unwrap().is_none(), "counter 1's output opened as counter 0");
    assert!(open_recipient(&mut h, &hs.pair_key, 1, &pk, &good, EPOCH).unwrap().is_none(), "counter 0's output opened as counter 1");
}

#[test]
fn the_keys_bind_the_pair_key_the_counter_and_the_commitment_each_alone() {
    let pair_key: PairKey = zeroize::Zeroizing::new([3u8; 32]);
    let cm: Field = [5u8; 32];
    let base = recipient_key(&pair_key, 0, &cm);
    let mut other = *pair_key;
    other[0] ^= 1;
    let mut cm2 = cm;
    cm2[17] ^= 1;
    assert_ne!(*base, *recipient_key(&zeroize::Zeroizing::new(other), 0, &cm), "the pair key is not bound");
    assert_ne!(*base, *recipient_key(&pair_key, 1, &cm), "the counter is not bound");
    assert_ne!(*base, *recipient_key(&pair_key, 0, &cm2), "the commitment is not bound");
    // The tag binds the pair key and the counter, and takes no commitment (a repeated counter repeats the tag: D-901).
    assert_ne!(recipient_tag(&pair_key, 0), recipient_tag(&pair_key, 1));
    assert_ne!(recipient_tag(&pair_key, 0), recipient_tag(&zeroize::Zeroizing::new(other), 0));
    // The change key and tag bind the change secret and the commitment.
    let secret = [4u8; 32];
    let mut secret2 = secret;
    secret2[31] ^= 1;
    assert_ne!(*change_key(&secret, &cm), *change_key(&secret2, &cm));
    assert_ne!(*change_key(&secret, &cm), *change_key(&secret, &cm2));
    assert_ne!(change_tag(&secret, &cm), change_tag(&secret2, &cm));
    assert_ne!(change_tag(&secret, &cm), change_tag(&secret, &cm2), "the change tag never repeats");
    // And the handshake's combiner binds each of its seven inputs alone.
    let (ss_kem, ss_dh, kem_ct, epk, pk, pk_d, ek) = ([1u8; KEM_SS_LEN], [2u8; 32], [3u8; KEM_CT_LEN], [4u8; EPK_LEN], [5u8; 32], [6u8; 32], [7u8; EK_LEN]);
    let base = combine(&ss_kem, &ss_dh, &kem_ct, &epk, &pk, &pk_d, &ek);
    let flip = |a: &[u8]| -> Vec<u8> {
        let mut v = a.to_vec();
        let last = v.len() - 1;
        v[last] ^= 1;
        v
    };
    let changed = [
        combine(&flip(&ss_kem).try_into().unwrap(), &ss_dh, &kem_ct, &epk, &pk, &pk_d, &ek),
        combine(&ss_kem, &flip(&ss_dh).try_into().unwrap(), &kem_ct, &epk, &pk, &pk_d, &ek),
        combine(&ss_kem, &ss_dh, &flip(&kem_ct).try_into().unwrap(), &epk, &pk, &pk_d, &ek),
        combine(&ss_kem, &ss_dh, &kem_ct, &flip(&epk).try_into().unwrap(), &pk, &pk_d, &ek),
        combine(&ss_kem, &ss_dh, &kem_ct, &epk, &flip(&pk).try_into().unwrap(), &pk_d, &ek),
        combine(&ss_kem, &ss_dh, &kem_ct, &epk, &pk, &flip(&pk_d).try_into().unwrap(), &ek),
        combine(&ss_kem, &ss_dh, &kem_ct, &epk, &pk, &pk_d, &flip(&ek).try_into().unwrap()),
    ];
    for (i, c) in changed.iter().enumerate() {
        assert_ne!(**c, *base, "combiner input {i} is not bound");
    }
}

// ---- (d) no shared keystream ----------------------------------------------------------------------------------------------------------------

#[test]
fn the_two_outputs_of_one_payment_never_share_a_keystream_including_a_payment_to_oneself() {
    let mut h = Hasher::new().unwrap();
    let alice = who(&mut h, 1);
    let cs = *alice.pair_keys().change_secret();
    let mut equal_tags = 0;
    for i in 0..64u8 {
        // A payment to oneself: the recipient output goes to the SAME wallet as the change, so one wallet holds both keys.
        let hs = handshake(alice.pair_address()).unwrap();
        let (v0, v1) = (70 + u64::from(i), 30 + u64::from(i));
        let (s0, s1) = ([i; 32], [i.wrapping_add(128); 32]);
        let o0 = seal_recipient(&mut h, &hs.pair_key, 0, &alice.address().pk, v0, &s0, EPOCH).unwrap();
        let o1 = seal_change(&mut h, &cs, &alice.address().pk, v1, &s1, EPOCH).unwrap();
        let k0 = keystream(&recipient_key(&hs.pair_key, 0, &o0.commitment));
        let k1 = keystream(&change_key(&cs, &o1.commitment));
        assert_ne!(k0, k1, "two outputs under one keystream");
        // The leak a shared keystream would be: ct0 xor ct1 == pt0 xor pt1.
        let leak: Vec<u8> = (0..CT_LEN).map(|j| o0.ciphertext[j] ^ o1.ciphertext[j]).collect();
        assert_ne!(leak, xor(&plain(v0, &s0), &plain(v1, &s1)), "ct0 xor ct1 equals pt0 xor pt1: one keystream");
        // And two recipient outputs of one pair (counters 0 and 1) never share one either.
        let o2 = seal_recipient(&mut h, &hs.pair_key, 1, &alice.address().pk, v1, &s1, EPOCH).unwrap();
        assert_ne!(keystream(&recipient_key(&hs.pair_key, 1, &o2.commitment)), k0);
        if o0.tag == o1.tag {
            equal_tags += 1;
        }
        // Both are found by the one wallet, as two different notes: one by its pair, one by its change secret.
        let mut payee = Payee::new(alice.pair_keys().clone());
        let found = payee.process_block(&mut h, &[tx(Some(&hs.trailer), vec![o0.clone(), o1.clone()])], 1).unwrap();
        assert_eq!(found.len(), 2, "{found:?}");
        assert_ne!(found[0].note.commitment, found[1].note.commitment);
        let mut by: Vec<FoundBy> = found.iter().map(|f| f.by).collect();
        by.sort_by_key(|b| matches!(b, FoundBy::Change));
        assert_eq!(by, vec![FoundBy::Pair { pair: 0, counter: 0 }, FoundBy::Change]);
    }
    // Equal tags would link a self-payment's two outputs on the public record; they are independent 4-byte values, a 2^-32 chance each time, never "always".
    assert_eq!(equal_tags, 0, "the recipient's tag and the change tag of a self-payment were equal");
}

// ---- (c) recover from seed -----------------------------------------------------------------------------------------------------------------

#[test]
fn a_wallet_rebuilt_from_the_seed_alone_recovers_every_note_and_the_balance_of_a_synthetic_chain() {
    let mut h = Hasher::new().unwrap();
    // Alice's wallet exists once, writes down its phrase, and is then GONE (nothing local survives but the phrase).
    let (entropy, alice) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    let phrase = Keys::phrase(&entropy).unwrap();
    let alice_addr: PairAddress = alice.pair_address().clone();
    let alice_cs = *alice.pair_keys().change_secret();
    let (bob, carol) = (who(&mut h, 2), who(&mut h, 3));
    let (bob_cs, carol_addr) = (*bob.pair_keys().change_secret(), carol.pair_address().clone());
    drop(alice);
    let (mut from_bob, mut from_alice) = (Payer::new(), Payer::new());
    let mut chain: Vec<PairTx> = Vec::new();
    let mut expected: Vec<(u64, u32, u64)> = Vec::new(); // (height, epoch, amount)
    for i in 0..30u8 {
        let epoch = 10 + u32::from(i);
        let height = 1 + u64::from(i);
        let seed_of = |k: u8| [i.wrapping_add(k); 32];
        // A mix: alice paid by bob (a first payment, a handshake to alice); alice's change after paying carol; two strangers; alice paying herself.
        let (trailer, outputs) = match i % 4 {
            0 => {
                let o = from_bob.pay(&mut h, &alice_addr, 1_000 + u64::from(i), &seed_of(0), epoch).unwrap();
                expected.push((height, epoch, 1_000 + u64::from(i)));
                (o.trailer, vec![o.output, seal_change(&mut h, &bob_cs, &bob.address().pk, 9, &seed_of(50), epoch).unwrap()])
            },
            1 => {
                let o = from_alice.pay(&mut h, &carol_addr, 77, &seed_of(0), epoch).unwrap();
                expected.push((height, epoch, 2_000 + u64::from(i)));
                (o.trailer, vec![o.output, seal_change(&mut h, &alice_cs, &alice_addr.pk, 2_000 + u64::from(i), &seed_of(50), epoch).unwrap()])
            },
            2 => {
                let o = from_bob.pay(&mut h, &carol_addr, 5, &seed_of(0), epoch).unwrap();
                (o.trailer, vec![o.output, seal_change(&mut h, &bob_cs, &bob.address().pk, 6, &seed_of(50), epoch).unwrap()])
            },
            _ => {
                let o = from_alice.pay(&mut h, &alice_addr, 3_000 + u64::from(i), &seed_of(0), epoch).unwrap();
                expected.push((height, epoch, 3_000 + u64::from(i)));
                expected.push((height, epoch, 4_000 + u64::from(i)));
                (o.trailer, vec![o.output, seal_change(&mut h, &alice_cs, &alice_addr.pk, 4_000 + u64::from(i), &seed_of(50), epoch).unwrap()])
            },
        };
        chain.push(PairTx { epoch, trailer: trailer.map(|t| t.to_vec()), outputs });
    }
    // The rebuilt wallet: the phrase, and nothing else.
    let (_, rebuilt) = Keys::from_phrase(&phrase, agc_constants::Network::MainNet, &mut h).unwrap();
    assert_eq!(*rebuilt.pair_address(), alice_addr);
    let scan = |from: usize, h: &mut Hasher| -> Payee {
        let mut p = Payee::new(rebuilt.pair_keys().clone());
        for (i, t) in chain.iter().enumerate().skip(from) {
            p.process_block(h, std::slice::from_ref(t), 1 + i as u64).unwrap();
        }
        p
    };
    let got = scan(0, &mut h);
    // A 4-byte tag of a stranger's output matches one of the wallet's about once in 2^32 outputs, and then the commitment check drops it: here, none.
    assert_eq!(got.work().dropped, 0);
    let mut found: Vec<(u64, u32, u64)> = got.notes().iter().map(|f| (f.height, f.note.stamp, f.note.amount)).collect();
    found.sort_unstable();
    expected.sort_unstable();
    assert_eq!(found, expected, "every note, with its height and epoch");
    assert_eq!(found.len(), 30, "one note for i%4 = 0 and 1, none for 2, two for 3, over 30 payments");
    let balance: u128 = got.notes().iter().map(|f| u128::from(f.note.amount)).sum();
    assert_eq!(balance, expected.iter().map(|e| u128::from(e.2)).sum::<u128>());
    // Each recovered note opens its commitment and is spendable: the nullifier is computable from the seed's own spend key.
    for f in got.notes() {
        assert!(f.note.verify(&mut h).unwrap());
        f.note.nullifier(&mut h, rebuilt.spend_key()).unwrap();
    }
    // Delete the start of the chain (a node that lost some blocks): the rest is still found, the lost notes are not invented.
    let partial = scan(10, &mut h);
    let partial_balance: u128 = partial.notes().iter().map(|f| u128::from(f.note.amount)).sum();
    assert!(partial.notes().len() < got.notes().len() && partial_balance < balance);
}

// ---- review patches: no clamping, no panics on hostile shapes -----------------------------------------------------------------------------------

/// The old format indexed an output by one byte and refused a 257th. This format indexes by a counter and watches a WINDOW of them past the highest found: a counter past
/// the window is never opened (and is never CLAMPED onto the last one: it has another tag), and one inside it is.
#[test]
fn a_counter_past_the_window_is_never_opened_and_never_clamped_onto_the_last_one() {
    let mut h = Hasher::new().unwrap();
    let bob = who(&mut h, 2);
    let pk = bob.address().pk;
    let hs = handshake(bob.pair_address()).unwrap();
    let first = seal_recipient(&mut h, &hs.pair_key, 0, &pk, 1, &[1; 32], EPOCH).unwrap();
    let mut payee = Payee::new(bob.pair_keys().clone());
    assert_eq!(payee.process_block(&mut h, &[tx(Some(&hs.trailer), vec![first])], 1).unwrap().len(), 1);
    let out = |h: &mut Hasher, n: u64, v: u64| seal_recipient(h, &hs.pair_key, n, &pk, v, &[(n % 250) as u8 + 2; 32], EPOCH).unwrap();
    // WINDOW + 1 is one past the 33 counters (0 to WINDOW) watched; WINDOW + 2 as well. The copies of the last watched one are not opened as it either.
    let (inside, past, past_again) = (out(&mut h, WINDOW, 10), out(&mut h, WINDOW + 1, 11), out(&mut h, WINDOW + 2, 12));
    let found = payee.process_block(&mut h, &[tx(None, vec![past.clone(), past_again.clone()])], 2).unwrap();
    assert!(found.is_empty(), "a counter past the window was opened: {found:?}");
    assert_eq!(past.tag, recipient_tag(&hs.pair_key, WINDOW + 1));
    let found = payee.process_block(&mut h, &[tx(None, vec![inside.clone(), inside])], 3).unwrap();
    assert_eq!(found.len(), 1, "the counter at the edge of the window is found once, and its copy is the same note");
    assert_eq!(found[0].by, FoundBy::Pair { pair: 0, counter: WINDOW });
    // The window moved with it: the counter that was past is now inside.
    let found = payee.process_block(&mut h, &[tx(None, vec![past, past_again])], 4).unwrap();
    assert_eq!(found.len(), 2);
}

#[test]
fn an_unusable_key_exchange_key_or_trailer_is_a_refusal_never_a_panic() {
    let mut h = Hasher::new().unwrap();
    let (alice, bob) = (who(&mut h, 1), who(&mut h, 2));
    let mut identity = [0u8; 32];
    identity[31] = 0x40; // arkworks' compressed point at infinity
    for pk_d in [identity, [0u8; 32], [0xff; 32]] {
        let mut to = alice.pair_address().clone();
        to.pk_d = pk_d;
        assert!(handshake(&to).is_err(), "{pk_d:?}");
    }
    // The payee's side: a trailer that is not a trailer is refused by name, whatever it holds.
    let hs = handshake(bob.pair_address()).unwrap();
    for len in [0usize, 1, 799, 801, 1_551] {
        assert!(bob.pair_keys().accept(&vec![0u8; len]).is_err(), "{len} bytes");
    }
    for epk in [[0u8; 32], identity, [0xff; 32]] {
        let mut t = hs.trailer;
        t[..EPK_LEN].copy_from_slice(&epk);
        assert!(bob.pair_keys().accept(&t).is_err(), "{epk:?}");
    }
    // And the payee's scan skips it and goes on: a bad trailer is counted, never a panic, never a pair.
    let mut bad = hs.trailer;
    bad[..EPK_LEN].copy_from_slice(&identity);
    let junk = seal_recipient(&mut h, &hs.pair_key, 0, &bob.address().pk, 1, &[1; 32], EPOCH).unwrap();
    let mut payee = Payee::new(bob.pair_keys().clone());
    assert!(payee.process_block(&mut h, &[tx(Some(&bad), vec![junk])], 1).unwrap().is_empty());
    assert_eq!(payee.bad_trailers(), 1);
    assert!(payee.pairs().is_empty());
}
