//! The I/O and edge-case matrix of Story 1.6's frozen section, run against the construction D-17 states.
//!
//! | Recipient scans  | a block with notes for them and for others | finds exactly their notes            |
//! | Wrong key        | a note for someone else                    | not detected, not decryptable        |
//! | Malformed bytes  | bytes that do not parse                    | wallet skips it; never crashes       |
//!
//! (The other half of the third row, "node rejects if the circuit binding fails": the binding is Story 2.4's in-circuit,
//! domain-tagged Poseidon2 digest per output in `circuits/payment/`, and the node's recompute-and-reject is Story 2.6's.
//! `bind/payment.sh` runs Story 2.4's own tests at this crate's `CT_LEN` of 88, including the one that swaps a
//! ciphertext after proving and requires the proof to fail. `ct_binding` and `bind/bind.sh` are a labelled alternative.)

use note_encryption::block::*;
use note_encryption::*;
use ark_ff::{BigInteger, PrimeField};
use ark_grumpkin::{Affine, Fq, Fr as Scalar};
use ark_serialize::{CanonicalDeserialize, Compress, SerializationError, Validate};
use chacha20poly1305::aead::{AeadInPlace, KeyInit};
use chacha20poly1305::ChaCha20Poly1305;
use zcash_note_encryption::note_bytes::NoteBytesData;
use zcash_note_encryption::{try_note_decryption, Domain, EphemeralKeyBytes};

const EPOCH: u32 = 11;

fn block_for(mine: &Ivk, n: usize, mine_positions: &[usize]) -> Vec<Vec<u8>> {
    make_block(n, EPOCH, &mine.address(), mine_positions, &other_addresses(16), 4)
}

// ---- Recipient scans ----------------------------------------------------------------------------------

#[test]
fn a_recipient_finds_exactly_their_notes_in_a_block_of_others() {
    let alice = wallet("alice", 0);
    let bob = wallet("bob", 0);
    let a_pos = [3usize, 40, 41, 199];
    let block = block_for(&alice, 300, &a_pos);
    let domain = AgcDomain { epoch: EPOCH };
    for mode in [ScanMode::ViewTag, ScanMode::TrialDecryptAll] {
        let r = scan_block(&domain, &alice, &block, mode);
        let idx: Vec<usize> = r.found.iter().map(|(i, _)| *i).collect();
        assert_eq!(idx, a_pos, "{mode:?}: exactly Alice's outputs, in order");
        for (i, note) in &r.found {
            assert_eq!(note.value, 1_000_000_000 + *i as u64, "the amount comes back exactly");
            assert_eq!(note.to, alice.address());
            // The wallet recomputes the commitment and it is the one published: the recipient's own check.
            assert_eq!(note.commitment().0, Output::from_bytes(&block[*i]).unwrap().cm.0);
        }
        assert_eq!(r.stats.malformed, 0);
        assert_eq!(r.stats.found, a_pos.len());
        // Bob, holding none of them, finds nothing.
        assert!(scan_block(&domain, &bob, &block, mode).found.is_empty(), "{mode:?}: Bob has no notes here");
    }
}

#[test]
fn two_recipients_in_one_block_each_find_only_their_own() {
    let alice = wallet("alice", 1);
    let bob = wallet("bob", 1);
    // Bob's notes are built by hand into positions Alice's `make_block` filled with "others".
    let mut block = block_for(&alice, 60, &[5, 6]);
    for i in [10usize, 11, 12] {
        let n = Note { to: bob.address(), value: 77 + i as u64, rseed: seed_bytes("bob-rseed", i as u64), epoch: EPOCH };
        block[i] = encrypt(&n).to_bytes();
    }
    let domain = AgcDomain { epoch: EPOCH };
    let a: Vec<_> = scan_block(&domain, &alice, &block, ScanMode::ViewTag).found.into_iter().map(|(i, _)| i).collect();
    let b: Vec<_> = scan_block(&domain, &bob, &block, ScanMode::ViewTag).found.into_iter().map(|(i, _)| i).collect();
    assert_eq!(a, [5, 6]);
    assert_eq!(b, [10, 11, 12]);
}

#[test]
fn the_view_tag_and_full_trial_decryption_find_the_same_notes() {
    let alice = wallet("alice", 2);
    let block = block_for(&alice, 500, &[0, 250, 499]);
    let d = AgcDomain { epoch: EPOCH };
    let tag = scan_block(&d, &alice, &block, ScanMode::ViewTag);
    let all = scan_block(&d, &alice, &block, ScanMode::TrialDecryptAll);
    assert_eq!(tag.found, all.found);
    // And the tag does its one job: ~1/256 of the other 497 outputs reach the AEAD (expected ~2, own 3).
    assert!(tag.stats.decrypted_attempts >= 3 && tag.stats.decrypted_attempts < 3 + 16, "{:?}", tag.stats);
    assert_eq!(all.stats.decrypted_attempts, 500, "without a tag every output is decrypted");
}

// ---- Wrong key ----------------------------------------------------------------------------------------

#[test]
fn a_note_for_someone_else_is_neither_detected_nor_decryptable() {
    let alice = wallet("alice", 3);
    let mallory = wallet("mallory", 3);
    let note = Note { to: alice.address(), value: 500, rseed: [1; 32], epoch: EPOCH };
    let out = encrypt(&note);
    let d = AgcDomain { epoch: EPOCH };
    // Not decryptable: the AEAD refuses Mallory's key (no plaintext at all).
    assert!(try_note_decryption(&d, &mallory, &out).is_none());
    // Not detected: the scan, in either mode, reports nothing.
    for mode in [ScanMode::ViewTag, ScanMode::TrialDecryptAll] {
        assert!(scan_block(&d, &mallory, &[out.to_bytes()], mode).found.is_empty());
    }
    // And the owner still can.
    assert_eq!(try_note_decryption(&d, &alice, &out).unwrap().0, note);
}

#[test]
fn the_wrong_epoch_context_does_not_let_a_note_be_misread() {
    // The commitment binds the epoch; a wallet reading a note under the wrong epoch must reject it, not accept a
    // note that will not spend.
    let alice = wallet("alice", 4);
    let out = encrypt(&Note { to: alice.address(), value: 9, rseed: [2; 32], epoch: 5 });
    assert!(try_note_decryption(&AgcDomain { epoch: 5 }, &alice, &out).is_some());
    assert!(try_note_decryption(&AgcDomain { epoch: 6 }, &alice, &out).is_none());
}

// ---- Malformed bytes ----------------------------------------------------------------------------------

fn good_output(alice: &Ivk) -> Output {
    encrypt(&Note { to: alice.address(), value: 42, rseed: [3; 32], epoch: EPOCH })
}

/// Grumpkin's base-field modulus p (= BN254's scalar field), 32 bytes little-endian, from the crate that defines it.
fn p_le() -> [u8; 32] {
    Fq::MODULUS.to_bytes_le().try_into().expect("32 bytes")
}

/// p + k, little-endian, k small. Panics if it would not fit in 32 bytes.
fn p_plus(k: u8) -> [u8; 32] {
    let mut b = p_le();
    let mut carry = k as u16;
    for byte in b.iter_mut() {
        let v = *byte as u16 + carry;
        *byte = v as u8;
        carry = v >> 8;
        if carry == 0 {
            break;
        }
    }
    assert_eq!(carry, 0);
    b
}

/// One malformed record: `good` with its 32-byte `epk` field replaced.
fn with_epk(good: &[u8], epk: [u8; 32]) -> Vec<u8> {
    let mut b = good.to_vec();
    b[32..64].copy_from_slice(&epk);
    b
}

#[test]
fn bytes_that_do_not_parse_are_skipped_and_counted_never_a_panic() {
    let alice = wallet("alice", 5);
    let good = good_output(&alice).to_bytes();
    let d = AgcDomain { epoch: EPOCH };

    // (a) records of the wrong length: refused by BOTH modes before any decoding.
    let wrong_length: Vec<Vec<u8>> = vec![
        vec![],                           // empty
        vec![0u8; 1],                     // one byte
        good[..OUTPUT_LEN - 1].to_vec(),  // one short
        [good.clone(), vec![0]].concat(), // one long
    ];
    // (b) records of the right length whose `epk` is no valid point, each for a different reason. Only the view-tag mode
    // decodes `epk` itself, so only it counts these as malformed (see `ScanStats::malformed`).
    let mut no_root = [0u8; 32];
    assert!((2u8..=255).any(|x| {
        no_root[0] = x;
        AgcDomain::epk(&EphemeralKeyBytes(no_root)).is_none()
    }), "some small x has no square root");
    let mut ident = [0u8; 32];
    ident[31] = 0x40; // the point-at-infinity flag, x = 0
    let mut both_flags = [0xffu8; 32]; // BOTH flag bits set (0xc0 in byte 31): refused as a bad flag pattern, and x is also above p
    both_flags[31] = 0xff;
    let bad_epk: Vec<(&str, Vec<u8>)> = vec![
        ("both flag bits set", with_epk(&good, both_flags)),
        ("all-0xff garbage record", vec![0xff; OUTPUT_LEN]),
        ("x = p, flags clear", with_epk(&good, p_le())),
        ("x = p + 1, flags clear", with_epk(&good, p_plus(1))),
        ("the identity", with_epk(&good, ident)),
        ("x with no square root", with_epk(&good, no_root)),
    ];
    for (why, b) in &bad_epk {
        assert_eq!(b.len(), OUTPUT_LEN, "{why}: right length, so the record itself parses");
        assert!(AgcDomain::epk(&EphemeralKeyBytes(b[32..64].try_into().unwrap())).is_none(), "{why}: and its epk does not");
    }

    let mut block: Vec<Vec<u8>> = wrong_length.clone();
    block.extend(bad_epk.iter().map(|(_, b)| b.clone()));
    block.push(good.clone());
    let (n_len, n_epk) = (wrong_length.len(), bad_epk.len());
    assert_eq!((n_len, n_epk), (4, 6));

    // EXACT counts, per mode.
    let r = scan_block(&d, &alice, &block, ScanMode::ViewTag); // must not panic
    assert_eq!(r.found.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [block.len() - 1], "only the well-formed note is read");
    assert_eq!(
        r.stats,
        ScanStats { outputs: block.len(), malformed: n_len + n_epk, decrypted_attempts: 1, found: 1 },
        "ViewTag decodes epk itself: wrong length AND bad epk are malformed, and only the good record reaches the AEAD"
    );
    let r = scan_block(&d, &alice, &block, ScanMode::TrialDecryptAll);
    assert_eq!(r.found.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [block.len() - 1]);
    assert_eq!(
        r.stats,
        ScanStats { outputs: block.len(), malformed: n_len, decrypted_attempts: n_epk + 1, found: 1 },
        "TrialDecryptAll hands a bad epk to try_note_decryption, which returns None: counted as an attempt, not as malformed"
    );

    // Each one on its own is also a clean skip, with these counts.
    for b in &wrong_length {
        for mode in [ScanMode::ViewTag, ScanMode::TrialDecryptAll] {
            let r = scan_block(&d, &alice, &[b.clone()], mode);
            assert!(r.found.is_empty());
            assert_eq!(r.stats, ScanStats { outputs: 1, malformed: 1, decrypted_attempts: 0, found: 0 });
        }
    }
    for (why, b) in &bad_epk {
        let r = scan_block(&d, &alice, &[b.clone()], ScanMode::ViewTag);
        assert_eq!(r.stats, ScanStats { outputs: 1, malformed: 1, decrypted_attempts: 0, found: 0 }, "{why}, ViewTag");
        let r = scan_block(&d, &alice, &[b.clone()], ScanMode::TrialDecryptAll);
        assert_eq!(r.stats, ScanStats { outputs: 1, malformed: 0, decrypted_attempts: 1, found: 0 }, "{why}, TrialDecryptAll");
    }
}

#[test]
fn a_flipped_ciphertext_bit_is_refused_by_the_aead() {
    let alice = wallet("alice", 6);
    let d = AgcDomain { epoch: EPOCH };
    let good = good_output(&alice).to_bytes();
    for pos in [96usize, 100, 135, 136, 151] {
        // ciphertext bytes 96..152: the body (96..136) and Poly1305's tag (136..152)
        let mut b = good.clone();
        b[pos] ^= 1;
        // The view tag still matches (byte 64 untouched), so the wallet does reach the AEAD, and it refuses.
        let r = scan_block(&d, &alice, &[b], ScanMode::ViewTag);
        assert!(r.found.is_empty(), "byte {pos}");
        assert_eq!(r.stats.decrypted_attempts, 1, "the tag matched, the AEAD said no");
    }
}

#[test]
fn griefing_a_commitment_to_100_and_a_ciphertext_for_5_is_caught_by_the_recipient_and_only_burns_the_sender() {
    // D-17's accepted failure mode: the circuit binds a HASH of the ciphertext, so it cannot see that the ciphertext
    // disagrees with the commitment. The recipient's own check does.
    let alice = wallet("alice", 7);
    let d = AgcDomain { epoch: EPOCH };
    let honest = Note { to: alice.address(), value: 100, rseed: [4; 32], epoch: EPOCH };
    let lie = Note { value: 5, ..honest.clone() };
    let mut out = encrypt(&lie); // ciphertext says 5 ...
    out.cm = honest.commitment(); // ... the published commitment says 100 (what the sender's proof was made for)
    let r = scan_block(&d, &alice, &[out.to_bytes()], ScanMode::ViewTag);
    assert!(r.found.is_empty(), "no note is credited: the wallet never believes 5, and cannot spend a 100 it cannot open");
    assert_eq!(r.stats.decrypted_attempts, 1, "the wallet did decrypt it, and knows at once it does not match");
    // Nothing was misdirected: the recipient learns nothing that lets them spend, and no value moved to anyone else.
}

#[test]
fn an_epk_taken_from_another_output_no_longer_opens_the_ciphertext() {
    // NOT the ZIP 212 check (that is the next test): swapping in another output's epk changes the ECDH, so the KDF key
    // changes and the AEAD refuses. Kept because it is a real property, under its honest name.
    let alice = wallet("alice", 8);
    let d = AgcDomain { epoch: EPOCH };
    let n = Note { to: alice.address(), value: 1, rseed: [5; 32], epoch: EPOCH };
    let other = Note { rseed: [6; 32], ..n.clone() };
    let mut out = encrypt(&n);
    out.epk = encrypt(&other).epk;
    let r = scan_block(&d, &alice, &[out.to_bytes()], ScanMode::TrialDecryptAll);
    assert!(r.found.is_empty());
}

/// Build an output BY HAND, as a sender who does not follow ZIP 212 would: the ephemeral secret `esk` is the sender's free
/// choice, not derived from `rseed`. Everything else is exactly what `encrypt()` does, so that with
/// `esk = derive_esk(note)` it reproduces `encrypt(note)` byte for byte (asserted below).
fn hand_built(note: &Note, esk: Scalar) -> Output {
    let esk = Esk::new(esk).expect("non-zero");
    let epk = AgcDomain::ka_derive_public(note, &esk);
    let epk_b = AgcDomain::epk_bytes(&epk);
    let secret = AgcDomain::ka_agree_enc(&esk, &note.to.pk_d);
    let key = AgcDomain::kdf(secret, &epk_b);
    let mut body = AgcDomain::note_plaintext_bytes(note, &()).0;
    let tag = ChaCha20Poly1305::new((&key).into()).encrypt_in_place_detached((&[0u8; 12]).into(), &[], &mut body).unwrap();
    let mut ct = [0u8; CIPHERTEXT_LEN];
    ct[..PLAINTEXT_LEN].copy_from_slice(&body);
    ct[PLAINTEXT_LEN..].copy_from_slice(&tag);
    let mut tag_field = [0u8; TAG_FIELD_LEN];
    tag_field[0] = view_tag(&secret);
    Output { cm: note.commitment(), epk: epk_b.0, tag_field, ct: NoteBytesData(ct) }
}

#[test]
fn the_zip_212_check_refuses_an_output_whose_aead_opens_and_whose_commitment_matches() {
    // ZIP 212's check, which the crate runs in `check_note_validity`: a note must reproduce its own `epk` from its
    // `rseed`. This output passes EVERY other check, and the asserts below prove it, so only that one can be refusing it.
    let alice = wallet("alice", 8);
    let d = AgcDomain { epoch: EPOCH };
    let note = Note { to: alice.address(), value: 1_000, rseed: [5; 32], epoch: EPOCH };
    let derived = AgcDomain::derive_esk(&note).unwrap().scalar();

    // Control: with the derived esk the hand-built path IS `encrypt()`, and the note is found.
    let honest = hand_built(&note, derived);
    assert_eq!(honest.to_bytes(), encrypt(&note).to_bytes(), "the hand-built path reproduces encrypt() byte for byte");
    for mode in [ScanMode::ViewTag, ScanMode::TrialDecryptAll] {
        assert_eq!(scan_block(&d, &alice, &[honest.to_bytes()], mode).found.len(), 1, "{mode:?}: the control is found");
    }

    // The attack: the same note, but epk comes from a different esk the sender chose freely.
    let rogue = hand_built(&note, derived + Scalar::from(1u64));
    assert_ne!(rogue.epk, honest.epk);
    // (1) the view tag matches,
    let epk_b = EphemeralKeyBytes(rogue.epk);
    let epk = AgcDomain::epk(&epk_b).expect("a valid point");
    let secret = AgcDomain::ka_agree_dec(&alice, &epk);
    assert_eq!(rogue.tag_field[0], view_tag(&secret), "the view tag matches");
    // (2) the AEAD opens under the recipient's key,
    let key = AgcDomain::kdf(secret, &epk_b);
    let mut body = rogue.ct.0[..PLAINTEXT_LEN].to_vec();
    let tag: [u8; 16] = rogue.ct.0[PLAINTEXT_LEN..].try_into().unwrap();
    ChaCha20Poly1305::new((&key).into()).decrypt_in_place_detached((&[0u8; 12]).into(), &[], &mut body, (&tag).into()).expect("the AEAD opens");
    // (3) the plaintext parses to a note whose commitment is exactly the published one,
    let (parsed, _to) = d.parse_note_plaintext_without_memo_ivk(&alice, &NoteBytesData(body.try_into().unwrap())).expect("it parses");
    assert_eq!(parsed, note);
    assert_eq!(parsed.commitment(), rogue.cm, "the commitment matches");
    // (4) and only the epk is wrong: it is not the epk this note's rseed derives.
    let derived_epk = AgcDomain::ka_derive_public(&parsed, &AgcDomain::derive_esk(&parsed).unwrap());
    assert_ne!(AgcDomain::epk_bytes(&derived_epk).0, rogue.epk);

    // Yet nothing is found, in either mode, and the view-tag path DID get as far as the AEAD.
    assert!(try_note_decryption(&d, &alice, &rogue).is_none());
    let r = scan_block(&d, &alice, &[rogue.to_bytes()], ScanMode::ViewTag);
    assert!(r.found.is_empty());
    assert_eq!(r.stats, ScanStats { outputs: 1, malformed: 0, decrypted_attempts: 1, found: 0 });
    assert!(scan_block(&d, &alice, &[rogue.to_bytes()], ScanMode::TrialDecryptAll).found.is_empty());
}

#[test]
fn the_ephemeral_key_decoder_refuses_every_bad_encoding_and_accepts_a_good_one() {
    // The decoder is the wallet's first contact with attacker-chosen bytes, so it is tested directly, not
    // only through a scan (a scan swallows the difference: a wrong epk just fails the tag).
    let alice = wallet("alice", 9);
    let good = good_output(&alice).epk;
    assert!(AgcDomain::epk(&EphemeralKeyBytes(good)).is_some());
    let mut ident = [0u8; 32];
    ident[31] = 0x40; // the point-at-infinity flag
    assert!(AgcDomain::epk(&EphemeralKeyBytes(ident)).is_none(), "the identity is no ephemeral key");
    let mut ident_junk = good;
    ident_junk[31] |= 0x40; // infinity flag over a real x: a second spelling of the identity
    assert!(AgcDomain::epk(&EphemeralKeyBytes(ident_junk)).is_none());
    // NOT an "x >= p" case, whatever the bytes look like: 0xff in byte 31 sets BOTH flag bits, so it is refused as a bad
    // flag pattern. `x >= p` with the flags clear is the next test.
    assert!(AgcDomain::epk(&EphemeralKeyBytes([0xff; 32])).is_none(), "both flag bits set (and x above p)");
    let mut both_flags = good;
    both_flags[31] |= 0xc0;
    assert!(AgcDomain::epk(&EphemeralKeyBytes(both_flags)).is_none(), "both flag bits set");
    // Some x in 2..=255 has no square root: the decoder must say so, not panic or pick a point.
    let no_root = (2u8..=255).any(|x| {
        let mut b = [0u8; 32];
        b[0] = x;
        AgcDomain::epk(&EphemeralKeyBytes(b)).is_none()
    });
    assert!(no_root);
    // The other sign is a different, equally valid point; the same x with the sign flipped decodes.
    let mut flipped = good;
    flipped[31] ^= 0x80;
    let (a, b) = (AgcDomain::epk(&EphemeralKeyBytes(good)).unwrap(), AgcDomain::epk(&EphemeralKeyBytes(flipped)).unwrap());
    assert_ne!(a, b);
    assert_eq!(a.get().x, b.get().x);
}

#[test]
fn an_x_at_or_above_the_modulus_is_refused_for_that_reason_with_the_flag_bits_clear() {
    let p = p_le();
    assert_eq!(p[31], 0x30, "p = 0x30644e72...: the top byte is 0x30");
    assert_eq!(p[31] & 0xc0, 0, "p < 2^254, so the two flag bits of byte 31 are free to be zero");
    // The control: x = 1 (Grumpkin's generator's x) with the flags clear is a valid point and decodes.
    let mut one = [0u8; 32];
    one[0] = 1;
    assert!(AgcDomain::epk(&EphemeralKeyBytes(one)).is_some(), "x = 1 is a point");
    // Its non-canonical spelling: p + 1 reduces to 1, so the point EXISTS, and only canonicity can refuse it.
    let mut top = [0xffu8; 32];
    top[31] = 0x3f; // 2^254 - 1: the largest value with both flag bits clear
    for (why, x) in [("x = p", p), ("x = p + 1 (reduces to the generator's x)", p_plus(1)), ("x = p + 2", p_plus(2)), ("x = 2^254 - 1", top)] {
        assert_eq!(x[31] & 0xc0, 0, "{why}: the flag bits are clear, so a refusal cannot be a flag refusal");
        // The upstream decoder refuses it as INVALID DATA, not as UNEXPECTED FLAGS ...
        let err = Affine::deserialize_with_mode(&x[..], Compress::Yes, Validate::No).expect_err(why);
        assert!(matches!(err, SerializationError::InvalidData), "{why}: {err:?}");
        // ... and so does ours.
        assert!(AgcDomain::epk(&EphemeralKeyBytes(x)).is_none(), "{why}");
    }
    // The contrast, so the two refusals cannot be confused: both flag bits set is a FLAG error.
    let mut flags = one;
    flags[31] |= 0xc0;
    let err = Affine::deserialize_with_mode(&flags[..], Compress::Yes, Validate::No).expect_err("both flags");
    assert!(matches!(err, SerializationError::UnexpectedFlags), "{err:?}");
}

#[test]
fn the_wrong_key_cannot_open_the_ciphertext_at_the_aead_level() {
    // "Not decryptable" means the AEAD itself refuses, not merely that a later commitment check does. Derive the
    // symmetric key as each wallet would, and try to open the raw ciphertext with it.
    use chacha20poly1305::aead::{AeadInPlace, KeyInit};
    use chacha20poly1305::ChaCha20Poly1305;
    let alice = wallet("alice", 10);
    let mallory = wallet("mallory", 10);
    let out = good_output(&alice);
    let epk_b = EphemeralKeyBytes(out.epk);
    let epk = AgcDomain::epk(&epk_b).unwrap();
    let open = |ivk: &Ivk| {
        let key = AgcDomain::kdf(AgcDomain::ka_agree_dec(ivk, &epk), &epk_b);
        let mut body = out.ct.0[..PLAINTEXT_LEN].to_vec();
        let tag: [u8; 16] = out.ct.0[PLAINTEXT_LEN..].try_into().unwrap();
        ChaCha20Poly1305::new((&key).into()).decrypt_in_place_detached((&[0u8; 12]).into(), &[], &mut body, (&tag).into()).map(|_| body)
    };
    let body = open(&alice).expect("the owner's key opens it");
    assert_eq!(u64::from_le_bytes(body[..8].try_into().unwrap()), 42);
    assert!(open(&mallory).is_err(), "another wallet's key must not open it");
}

#[test]
#[should_panic(expected = "is not below the block size")]
fn make_block_refuses_a_mine_position_past_the_end() {
    // Position 8 of an 8-output block does not exist: the block would carry none of "our" notes there.
    let alice = wallet("alice", 0);
    let _ = block_for(&alice, 8, &[0, 8]);
}

#[test]
#[should_panic(expected = "is given twice")]
fn make_block_refuses_a_mine_position_given_twice() {
    // [3, 3] would put one of "our" notes in the block where the caller counts two.
    let alice = wallet("alice", 0);
    let _ = block_for(&alice, 8, &[3, 3]);
}
