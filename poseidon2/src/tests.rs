//! Known answers of `circuits/payment/README.md` section 3.4, the boundary, and the mutants (CHECKLIST rule 6).
use super::*;

fn from_u64(x: u64) -> Field {
    let mut f = [0u8; 32];
    f[24..].copy_from_slice(&x.to_be_bytes());
    f
}

fn tag(name: &str) -> Field {
    let mut f = [0u8; 32];
    f[32 - name.len()..].copy_from_slice(name.as_bytes());
    f
}

fn hex(f: &Field) -> String {
    let mut s = String::from("0x");
    for b in f {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

fn h(inputs: &[Field]) -> Field {
    hash(inputs).expect("canonical inputs")
}

fn node(l: &Field, r: &Field) -> Field {
    h(&[tag("AGC/v1/node"), *l, *r])
}

const PK_1: &str = "0x203af5eb93c957e7cf1129b92ab72675ae26a8ea46e9918dfd5ddf943c42ac5c";
const NOTE_2_3_4_5: &str = "0x19def547cd150a0baf905cb566ac50bd4e48b855b7472afd07544a68544de0f7";
const NODE_6_7: &str = "0x2db4a350d1ff19e553018f4cd5018fb77175f7d4350b5caeb200c73e412e13b7";
/// Story 24.7a (D-900): the nullifier is `H(TAG_NULLIFIER, sk, commitment, r)`. The OLD two-input answer for (8, 9), `0x1fef91b9...8ecf`, is the removed
/// statement's and is no longer computed anywhere in this crate (the wallet's and the node's own tests still read it until Story 24.7a's P4 and P5 move them).
const NULLIFIER_8_9_10: &str = "0x0add4e501f577f660ad4dd582597709fdb66b5e0b84db258b5796034fe336aec";
const CIPHERTEXT: &str = "0x1f86489a5fcba4c3c470b505ffb0b069c90bdd8565ebaf57440194a7bccca25c";
const ROOT: &str = "0x22d08c9aeb293f97ce3805429b51eb43d6d1ecf8045dd42866f7e5411b16c4c8";
const EMPTY_1: &str = "0x0acac2fdb94b081e2a3363a8260437b62665ebc2f9fd15d59adf9ddb576ec384";
const EMPTY_40: &str = "0x1076d36ba8a290516df3cf0a61632241b6dfb9bd5d236190f113791104f5cfba";

/// The ciphertext digest of README section 3.4 (CT_LEN 88, tag field 32, 31-byte words), built here from the sponge alone.
fn ciphertext_digest(prm: &Spec) -> Field {
    let pat = |n: usize, s: usize| -> Vec<u8> { (0..n).map(|i| ((i * 7 + s) % 256) as u8).collect() };
    let mut blob = pat(88, 3);
    blob.extend(pat(32, 5));
    let mut input = vec![tag("AGC/v1/ciphertext"), from_u64(blob.len() as u64)];
    for chunk in blob.chunks(31) {
        let mut f = [0u8; 32];
        f[32 - chunk.len()..].copy_from_slice(chunk);
        input.push(f);
    }
    let fr: Vec<Fr> = input.iter().map(|f| Fr::from_be_bytes_mod_order(f)).collect();
    to_field(prm.sponge(&fr))
}

fn root_through(spec: &Spec) -> Field {
    // README section 3.3: bit l of the index is 1 when the node on the way up is the RIGHT child at level l.
    let nd = |l: &Field, r: &Field| {
        let fr: Vec<Fr> = [tag("AGC/v1/node"), *l, *r].iter().map(|f| Fr::from_be_bytes_mod_order(f)).collect();
        to_field(spec.sponge(&fr))
    };
    let mut cur = from_u64(42);
    for level in 0..40u64 {
        let sib = from_u64(1000 + level);
        cur = if (12345u64 >> level) & 1 == 1 { nd(&sib, &cur) } else { nd(&cur, &sib) };
    }
    cur
}

fn empty(spec: &Spec, level: usize) -> Field {
    let mut z = [0u8; 32];
    for _ in 0..level {
        let fr: Vec<Fr> = [tag("AGC/v1/node"), z, z].iter().map(|f| Fr::from_be_bytes_mod_order(f)).collect();
        z = to_field(spec.sponge(&fr));
    }
    z
}

/// Every known answer the node or the wallet computes, as one list of (name, got, want) for a given parameter set.
fn answers(spec: &Spec) -> Vec<(&'static str, String, &'static str)> {
    let hs = |inputs: &[Field]| {
        let fr: Vec<Fr> = inputs.iter().map(|f| Fr::from_be_bytes_mod_order(f)).collect();
        hex(&to_field(spec.sponge(&fr)))
    };
    vec![
        ("pk(1)", hs(&[tag("AGC/v1/pk"), from_u64(1)]), PK_1),
        ("note(2,3,4,5)", hs(&[tag("AGC/v1/note"), from_u64(2), from_u64(3), from_u64(4), from_u64(5)]), NOTE_2_3_4_5),
        ("node(6,7)", hs(&[tag("AGC/v1/node"), from_u64(6), from_u64(7)]), NODE_6_7),
        ("nullifier(8,9,10)", hs(&[tag("AGC/v1/nullifier"), from_u64(8), from_u64(9), from_u64(10)]), NULLIFIER_8_9_10),
        ("ciphertext", hex(&ciphertext_digest(spec)), CIPHERTEXT),
        ("root", hex(&root_through(spec)), ROOT),
        ("empty[1]", hex(&empty(spec, 1)), EMPTY_1),
        ("empty[40]", hex(&empty(spec, 40)), EMPTY_40),
    ]
}

fn all_pass(spec: &Spec) -> bool {
    answers(spec).iter().all(|(_, got, want)| got == want)
}

#[test]
fn every_known_answer_of_readme_3_4_that_the_node_or_wallet_computes() {
    for (name, got, want) in answers(&Spec::agc()) {
        assert_eq!(got, want, "{name}");
    }
}

#[test]
fn the_public_hash_gives_the_known_answers() {
    assert_eq!(hex(&h(&[tag("AGC/v1/pk"), from_u64(1)])), PK_1);
    assert_eq!(hex(&node(&from_u64(6), &from_u64(7))), NODE_6_7);
    let mut z = [0u8; 32];
    for level in 1..=40 {
        z = node(&z, &z);
        if level == 1 {
            assert_eq!(hex(&z), EMPTY_1);
        }
    }
    assert_eq!(hex(&z), EMPTY_40);
}

#[test]
fn constants_are_canonical_and_complete() {
    let all = constants::EXTERNAL_RC_FIRST
        .iter()
        .chain(constants::EXTERNAL_RC_LAST.iter())
        .flat_map(|r| r.iter())
        .chain(constants::INTERNAL_RC.iter())
        .chain(constants::INTERNAL_DIAG.iter());
    let mut n = 0;
    for s in all {
        assert_eq!(s.len(), 64);
        assert!(s.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')), "{s}");
        let mut b = [0u8; 32];
        for i in 0..32 {
            b[i] = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap();
        }
        assert!(is_canonical(&b), "{s}");
        n += 1;
    }
    assert_eq!(n, 16 + 16 + 56 + 4);
    let spec = Spec::agc();
    assert_eq!((spec.rc_first.len(), spec.rc_last.len(), spec.rc_internal.len()), (4, 4, 56));
}

#[test]
fn the_modulus_constant_is_the_fields() {
    let m = Fr::MODULUS.to_bytes_be();
    assert_eq!(m.as_slice(), &BN254_FR_MODULUS_BE[..]);
}

#[test]
fn non_canonical_input_is_refused_at_every_position_before_hashing() {
    let mut p_plus_1 = BN254_FR_MODULUS_BE;
    p_plus_1[31] += 1;
    let mut p_minus_1 = BN254_FR_MODULUS_BE;
    p_minus_1[31] -= 1;
    let bad = [BN254_FR_MODULUS_BE, p_plus_1, [0xFF; 32], [0x31; 32]];
    let good = [from_u64(1), from_u64(2), from_u64(3), p_minus_1];
    for width in 1..=4usize {
        for pos in 0..width {
            for b in &bad {
                let mut inputs: Vec<Field> = good[..width].to_vec();
                inputs[pos] = *b;
                assert_eq!(hash(&inputs), Err(Error::NonCanonical { index: pos }), "width {width} pos {pos}");
            }
        }
    }
    // The first offender is the one named.
    assert_eq!(hash(&[from_u64(1), [0xFF; 32], BN254_FR_MODULUS_BE]), Err(Error::NonCanonical { index: 1 }));
    // The largest canonical value hashes, in every position, and is not reduced into something else.
    for pos in 0..3 {
        let mut inputs = [from_u64(1), from_u64(2), from_u64(3)];
        inputs[pos] = p_minus_1;
        assert!(hash(&inputs).is_ok());
    }
    assert_ne!(h(&[p_minus_1]), h(&[[0u8; 32]]));
}

#[test]
fn the_edge_shapes_do_not_panic_and_differ() {
    // empty, one, exact multiples of the rate, and a long input
    let mut seen = std::collections::HashSet::new();
    for n in [0usize, 1, 2, 3, 4, 5, 6, 7, 16, 100] {
        let inputs = vec![from_u64(9); n];
        assert!(seen.insert(h(&inputs)), "length {n}: the length must be domain-separated by the capacity");
    }
    // Zero padding must not collide with real zeros: [x] vs [x, 0] vs [x, 0, 0] (the capacity carries N).
    let x = from_u64(5);
    assert_ne!(h(&[x]), h(&[x, [0u8; 32]]));
    assert_ne!(h(&[x, [0u8; 32]]), h(&[x, [0u8; 32], [0u8; 32]]));
}

// ---- mutants: one parameter at a time, each must make a known-answer test fail (CHECKLIST rule 6) -------------------------

#[test]
fn the_unmutated_spec_passes_so_the_mutants_below_mean_something() {
    assert!(all_pass(&Spec::agc()));
}

#[test]
fn mutant_one_external_round_constant_is_noticed() {
    let mut m = Spec::agc();
    m.rc_first[2][1] += Fr::from(1u64);
    assert!(!all_pass(&m));
    let mut m = Spec::agc();
    m.rc_last[3][3] += Fr::from(1u64);
    assert!(!all_pass(&m));
}

#[test]
fn mutant_one_internal_round_constant_is_noticed() {
    for i in [0usize, 27, 55] {
        let mut m = Spec::agc();
        m.rc_internal[i] += Fr::from(1u64);
        assert!(!all_pass(&m), "internal constant {i}");
    }
}

#[test]
fn mutant_one_mds_entry_is_noticed() {
    for (i, j) in [(0usize, 0usize), (1, 2), (3, 3)] {
        let mut m = Spec::agc();
        m.mds[i][j] += 1;
        assert!(!all_pass(&m), "mds[{i}][{j}]");
    }
}

#[test]
fn mutant_one_internal_diagonal_entry_is_noticed() {
    let mut m = Spec::agc();
    m.diag[2] += Fr::from(1u64);
    assert!(!all_pass(&m));
}

#[test]
fn mutant_the_number_of_full_or_partial_rounds_is_noticed() {
    let mut m = Spec::agc();
    m.rc_first.pop();
    assert!(!all_pass(&m), "one fewer initial full round");
    let mut m = Spec::agc();
    m.rc_last.pop();
    assert!(!all_pass(&m), "one fewer final full round");
    let mut m = Spec::agc();
    m.rc_internal.pop();
    assert!(!all_pass(&m), "one fewer partial round");
    let mut m = Spec::agc();
    m.rc_internal.push(Fr::from(7u64));
    assert!(!all_pass(&m), "one more partial round");
}

#[test]
fn mutant_the_capacity_initial_value_is_noticed() {
    let mut m = Spec::agc();
    m.iv_shift = 63;
    assert!(!all_pass(&m));
    let mut m = Spec::agc();
    m.iv_shift = 0;
    assert!(!all_pass(&m));
}

#[test]
fn mutant_the_rate_is_noticed() {
    let mut m = Spec::agc();
    m.rate = 2;
    assert!(!all_pass(&m));
    let mut m = Spec::agc();
    m.rate = 1;
    assert!(!all_pass(&m));
}

#[test]
fn mutant_the_sbox_exponent_is_noticed() {
    let mut m = Spec::agc();
    m.sbox = 7;
    assert!(!all_pass(&m));
    let mut m = Spec::agc();
    m.sbox = 3;
    assert!(!all_pass(&m));
}

/// The addition-only `M_E` of the production path equals the generic matrix product, on structured and pseudo-random states.
#[test]
fn the_fast_external_matrix_equals_the_generic_one() {
    let spec = Spec::agc();
    let mut x = Fr::from(12345u64);
    for i in 0..1000u64 {
        let mut s = [Fr::zero(); 4];
        for l in s.iter_mut() {
            x = x.square() + Fr::from(i + 3);
            *l = x;
        }
        assert_eq!(Spec::external_matrix_fast(&s), spec.external_matrix_generic(&s));
    }
    let edge = [Fr::zero(), Fr::from(1u64), -Fr::from(1u64), Fr::zero()];
    assert_eq!(Spec::external_matrix_fast(&edge), spec.external_matrix_generic(&edge));
}

/// Item 1: a malformed constant FAILS LOUD (an error here, a panic at `Spec` construction), never zero and never reduced.
#[test]
fn a_malformed_constant_is_refused_never_zeroed_or_reduced() {
    let ok = "0".repeat(63) + "1";
    assert!(try_fr_from_hex(&ok).is_ok());
    assert!(try_fr_from_hex("").is_err());
    assert!(try_fr_from_hex(&"0".repeat(63)).is_err(), "short");
    assert!(try_fr_from_hex(&"0".repeat(65)).is_err(), "long");
    assert!(try_fr_from_hex(&("0".repeat(63) + "g")).is_err(), "non-hex");
    assert!(try_fr_from_hex(&("0".repeat(63) + "A")).is_err(), "uppercase");
    let modulus: String = BN254_FR_MODULUS_BE.iter().map(|b| format!("{b:02x}")).collect();
    assert!(try_fr_from_hex(&modulus).is_err(), "equal to the modulus");
    assert!(try_fr_from_hex(&"f".repeat(64)).is_err(), "above the modulus");
}

#[test]
#[should_panic(expected = "bad constant")]
fn the_panicking_parser_panics_on_a_bad_constant() {
    fr_from_hex("zz");
}

/// Item 2: the fail-fast known answer: the production spec reproduces node(6, 7), and a spec with one constant changed does not, which is
/// what the check in `spec()` would catch.
#[test]
fn the_production_spec_reproduces_node_6_7_and_a_broken_one_does_not() {
    assert_eq!(node_6_7_of(&Spec::agc()), crate::NODE_6_7);
    let mut m = Spec::agc();
    m.rc_internal[10] += Fr::from(1u64);
    assert_ne!(node_6_7_of(&m), crate::NODE_6_7);
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

// Story 24.7a P7b: `the_digest_equals_the_vector_files_known_answers` (the 73-byte `ciphertext_digest` and its `BLOB_LEN`) is removed with the function; the new digests' known
// answers are `story_17_27_*` below, held against the vector files the same way.

/// The value of `"key":"..."` on one line of a vector file (the Rust bin writes one entry a line, with no spaces; this crate has no JSON reader on purpose).
fn text_of<'a>(line: &'a str, key: &str) -> &'a str {
    let open = format!("\"{key}\":\"");
    let from = line.find(&open).unwrap_or_else(|| panic!("no {key}")) + open.len();
    &line[from..from + line[from..].find('"').expect("a closed string")]
}

fn field_of(s: &str) -> Field {
    unhex(s.strip_prefix("0x").expect("0x")).try_into().expect("32 bytes")
}

/// Story 17.27: the trailer hash and the two digests of the NEW statement equal what Story 17.26a's vector files hold (written by `circuits/plonk/vectors/`,
/// which spells the three out from the sponge itself and does not call these functions), and `circuits/plonk/REGISTRY.md` section 9's known answers.
#[test]
fn story_17_27_the_trailer_hash_and_the_two_digests_equal_the_vector_files() {
    const ONE: &str = include_str!("../../circuits/plonk/testdata/cases.json");
    const TWO: &str = include_str!("../../circuits/plonk/testdata/cases2.json");
    assert_eq!((HANDSHAKE_TRAILER_LEN, PAIR_TAG_LEN, PAIR_BLOB_LEN), (800, 4, 44));

    // The two digests: every entry of `digest_vectors`, both slots.
    let (mut slot0, mut slot1) = (0, 0);
    for line in ONE.lines().filter(|l| l.trim_start().starts_with("{\"slot\":")) {
        let ct: [u8; CT_LEN] = unhex(text_of(line, "ct")).try_into().unwrap();
        let view_tag: [u8; PAIR_TAG_LEN] = unhex(text_of(line, "tag")).try_into().unwrap();
        let want = field_of(text_of(line, "out"));
        if line.contains("{\"slot\":0,") {
            assert_eq!(pair_digest_slot0(&ct, &view_tag, &field_of(text_of(line, "h"))).unwrap(), want, "{line}");
            slot0 += 1;
        } else {
            assert!(line.contains("{\"slot\":1,"), "{line}");
            assert_eq!(pair_digest_slot1(&ct, &view_tag).unwrap(), want, "{line}");
            slot1 += 1;
        }
    }
    assert_eq!((slot0, slot1), (46, 46), "every digest vector was read");

    // The trailer hash: the two known answers, and the vector files' `trailer_hash` values.
    let handshake: [u8; HANDSHAKE_TRAILER_LEN] = std::array::from_fn(|i| ((i * 7 + 7) % 256) as u8);
    let none = trailer_hash(None).unwrap();
    let some = trailer_hash(Some(&handshake)).unwrap();
    assert_eq!(hex(&none), "0x035d39663f7cbb3a470afd2d838bd2b02493b6f25157fd208cbd00463ca59592");
    assert_eq!(hex(&some), "0x0d12d0b1db8738bfa72fdc7bd330689c0dd30686fc06e0e82362601d5516104e");
    for (file, flag0) in [(ONE, 29), (TWO, 12)] {
        let accepted: Vec<&str> = file.lines().filter(|l| l.contains("\"expect\":\"accept\"")).collect();
        assert_eq!(accepted.iter().filter(|l| text_of(l, "trailer_hash") == hex(&none)).count(), flag0);
        let first: Vec<&&str> = accepted.iter().filter(|l| text_of(l, "name") == "handshake_trailer").collect();
        assert_eq!(first.len(), 1);
        assert_eq!(text_of(first[0], "trailer_hash"), hex(&some));
        // The digests inside a whole case: slot 0 absorbs the case's trailer hash, slot 1 does not.
        for line in accepted {
            let bytes = |key: &str| unhex(text_of(line, key));
            let h = field_of(text_of(line, "trailer_hash"));
            let d0 = pair_digest_slot0(&bytes("cipher0").try_into().unwrap(), &bytes("tag0").try_into().unwrap(), &h).unwrap();
            let d1 = pair_digest_slot1(&bytes("cipher1").try_into().unwrap(), &bytes("tag1").try_into().unwrap()).unwrap();
            assert_eq!(hex(&d0), text_of(line, "ct0"));
            assert_eq!(hex(&d1), text_of(line, "ct1"));
        }
    }

    // A trailer hash that is not a field element is refused, never reduced.
    assert!(pair_digest_slot0(&[0; CT_LEN], &[0; PAIR_TAG_LEN], &BN254_FR_MODULUS_BE).is_err());
    // Every byte of the trailer is in `h`.
    for i in [0, 29, 30, 400, 798, 799] {
        let mut t = handshake;
        t[i] ^= 1;
        assert_ne!(trailer_hash(Some(&t)).unwrap(), some, "trailer byte {i}");
    }
}

/// Story 24.7a (D-909 section 2 item 2), the poseidon2 half: the new nullifier `H(TAG_NULLIFIER, sk, commitment, r)` of the public hash equals the known answer of
/// `circuits/plonk/REGISTRY.md` and the Rust vector file's (`cases.json`, role `nullifier`, which the Go circuit is checked against by
/// `TestStory247aTheNullifierKnownAnswerEqualsRusts` in `circuits/plonk/payment`); a different `r` is another nullifier, and the old answer is not computed.
/// The wallet's hash and the node's `chain_storage/poseidon2.rs` carry the same literal once Story 24.7a's P5 and P4 move their code; the four-way test is the
/// wallet's `story_24_7a_the_nullifier_known_answer_is_equal_in_poseidon2_the_wallet_and_the_node`.
#[test]
fn story_24_7a_the_nullifier_known_answer_is_equal_in_poseidon2_and_the_go_vector() {
    const ONE: &str = include_str!("../../circuits/plonk/testdata/cases.json");
    const REGISTRY: &str = include_str!("../../circuits/plonk/REGISTRY.md");
    let nf = |sk: u64, c: u64, r: u64| h(&[tag("AGC/v1/nullifier"), from_u64(sk), from_u64(c), from_u64(r)]);
    assert_eq!(hex(&nf(8, 9, 10)), NULLIFIER_8_9_10);
    assert!(REGISTRY.contains(&format!("nullifier(8, 9, 10)        = {NULLIFIER_8_9_10}")), "REGISTRY.md does not carry the known answer");
    // the vector file's nullifier role: every entry of it, each three inputs, equals this crate's hash
    let mut seen = 0;
    for line in ONE.lines().filter(|l| l.contains("\"role\":\"nullifier\"")) {
        let ins: Vec<Field> = line[line.find("\"in\":[").unwrap() + 6..line.find("],\"out\"").unwrap()]
            .split(',')
            .map(|x| field_of(x.trim().trim_matches('"')))
            .collect();
        assert_eq!(ins.len(), 3, "{line}");
        assert_eq!(hex(&h(&[tag("AGC/v1/nullifier"), ins[0], ins[1], ins[2]])), text_of(line, "out"), "{line}");
        seen += 1;
    }
    assert!(seen >= 3, "too few nullifier vectors: {seen}");
    // `r` is in the hash: another r, another nullifier; and the old two-input answer is not what any three inputs give here
    assert_ne!(nf(8, 9, 11), nf(8, 9, 10));
    assert_ne!(nf(8, 9, 0), nf(8, 9, 10));
    assert_ne!(hex(&nf(8, 9, 10)), "0x1fef91b96c1ec9c8b325cb087a1cee5db13377d4a45b42ceca100d98cb358ecf");
}
