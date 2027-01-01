//! Story 24.7 (D-848 item 2, D-900, D-901, D-902, D-907): the pair-key handshake, its keys and the payer's and payee's state. Written beside the running path; since Story 24.7a the wallet's `send`, `scan` and CLI run on it.
//!
//! The known-answer, many-pairs and state-machine tests need `--features test-esk` (chosen randomness and a chosen pair key exist only there); without it this
//! file FAILS, it never skips (DW-819's rule):
//! `cargo test --release --locked --features test-esk --test story_24_7 -- --test-threads=1`.

// A build without the feature must fail here, never skip the tests below.
#[cfg(not(feature = "test-esk"))]
#[test]
fn story_24_7_needs_the_test_esk_feature() {
    panic!("run this suite with `--features test-esk`: its known answers choose the handshake's randomness, and that entry point is not in a default build");
}

#[cfg(feature = "test-esk")]
mod suite {
    use agc_constants::Network::{self, LocalNet, MainNet, TestNet};
    use blake2b_simd::Params;
    use hmac::{Hmac, Mac};
    use ml_kem::{array::Array, Decapsulate, DecapsulationKey, EncapsulationKey, KeyExport, MlKem512};
    use rand::RngCore;
    use sha2::{Digest, Sha256, Sha512};
    use std::collections::{HashMap, HashSet};
    use std::path::{Path, PathBuf};
    use wallet::enc;
    use wallet::hash::Hasher;
    use wallet::keys::{label, KeyError, Keys, Role};
    use wallet::pair::*;
    use wallet::pair_state::*;

    // ---- helpers -------------------------------------------------------------------------------------------------------------------------------

    fn hx(b: &[u8]) -> String {
        hex::encode(b)
    }

    fn unhex(s: &str) -> Vec<u8> {
        hex::decode(s).unwrap()
    }

    fn sha(b: &[u8]) -> String {
        hx(&Sha256::digest(b))
    }

    fn random<const N: usize>() -> [u8; N] {
        let mut b = [0u8; N];
        rand::rngs::OsRng.fill_bytes(&mut b);
        b
    }

    fn who(h: &mut Hasher, n: u8) -> PairKeys {
        PairKeys::from_entropy(&[n; 32], MainNet, h).unwrap()
    }

    /// BLAKE2b-256 as the document writes it, computed here and not through the wallet.
    fn b2(personal: &str, key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
        let mut p = Params::new();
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

    fn mac(label: &[u8], msg: &[u8]) -> [u8; 64] {
        let mut m = <Hmac<Sha512> as Mac>::new_from_slice(label).unwrap();
        m.update(msg);
        m.finalize().into_bytes().into()
    }

    fn bip39_seed(entropy: &[u8]) -> [u8; 64] {
        bip39::Mnemonic::from_entropy_in(bip39::Language::English, entropy).unwrap().to_seed("")
    }

    fn decapsulation_key(seed: &[u8]) -> DecapsulationKey<MlKem512> {
        DecapsulationKey::<MlKem512>::from_seed(Array::try_from(seed).unwrap())
    }

    /// A chain in memory: block `h` is `blocks[h - 1]`.
    #[derive(Default)]
    struct Mem {
        blocks: Vec<Vec<PairTx>>,
    }

    impl Mem {
        /// Mines one block and returns its height.
        fn mine(&mut self, txs: Vec<PairTx>) -> u64 {
            self.blocks.push(txs);
            self.blocks.len() as u64
        }
        fn empty(&mut self, n: u64) {
            for _ in 0..n {
                self.mine(Vec::new());
            }
        }
        fn tags(&self) -> Vec<[u8; 4]> {
            self.blocks.iter().flatten().flat_map(|t| t.outputs.iter().map(|o| o.tag)).collect()
        }
    }

    impl PairChain for Mem {
        type Error = String;
        fn tip(&mut self) -> Result<u64, String> {
            Ok(self.blocks.len() as u64)
        }
        fn block(&mut self, height: u64) -> Result<Vec<PairTx>, String> {
            self.blocks.get((height - 1) as usize).cloned().ok_or_else(|| format!("no block {height}"))
        }
    }

    const EPOCH: u32 = 6;

    fn tx(trailer: Option<&[u8]>, outputs: Vec<PairOutput>) -> PairTx {
        PairTx { epoch: EPOCH, trailer: trailer.map(<[u8]>::to_vec), outputs }
    }

    /// A first payment of `value` to `to`, and the pair key the payer keeps.
    fn first(h: &mut Hasher, to: &PairAddress, value: u64) -> (PairTx, PairKey) {
        let hs = handshake(to).unwrap();
        let out = seal_recipient(h, &hs.pair_key, 0, &to.pk, value, &random(), EPOCH).unwrap();
        (tx(Some(&hs.trailer), vec![out]), hs.pair_key)
    }

    /// A repeat payment at counter `n`: no trailer.
    fn repeat(h: &mut Hasher, to: &PairAddress, key: &PairKey, n: u64, value: u64) -> PairTx {
        tx(None, vec![seal_recipient(h, key, n, &to.pk, value, &random(), EPOCH).unwrap()])
    }

    fn scanned(h: &mut Hasher, keys: &PairKeys, chain: &mut Mem) -> Payee {
        let mut p = Payee::new(keys.clone());
        p.sync(h, chain).unwrap();
        p
    }

    fn values(p: &Payee) -> Vec<u64> {
        let mut v: Vec<u64> = p.notes().iter().map(|f| f.note.amount).collect();
        v.sort_unstable();
        v
    }

    fn counters(p: &Payee) -> Vec<u64> {
        let mut v: Vec<u64> = p
            .notes()
            .iter()
            .filter_map(|f| match f.by {
                FoundBy::Pair { counter, .. } => Some(counter),
                FoundBy::Change | FoundBy::Import => None,
            })
            .collect();
        v.sort_unstable();
        v
    }

    // ---- ML-KEM-512 --------------------------------------------------------------------------------------------------------------------------------

    fn vectors() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors/ml-kem-512")
    }

    /// One filtered ACVP file, its bytes pinned.
    fn acvp(name: &str, pin: &str) -> serde_json::Value {
        let bytes = std::fs::read(vectors().join(name)).unwrap();
        assert_eq!(sha(&bytes), pin, "{name} is not the committed vector file (README.md in that directory)");
        serde_json::from_slice(&bytes).unwrap()
    }

    /// `(prompt case, expected case)` of one group.
    fn cases(prompt: &serde_json::Value, expected: &serde_json::Value, tg: u64) -> Vec<(serde_json::Value, serde_json::Value)> {
        let group = |d: &serde_json::Value| d["testGroups"].as_array().unwrap().iter().find(|g| g["tgId"] == tg).unwrap()["tests"].as_array().unwrap().clone();
        let want: HashMap<u64, serde_json::Value> = group(expected).into_iter().map(|t| (t["tcId"].as_u64().unwrap(), t)).collect();
        group(prompt).into_iter().map(|t| (t.clone(), want[&t["tcId"].as_u64().unwrap()].clone())).collect()
    }

    fn field(v: &serde_json::Value, k: &str) -> Vec<u8> {
        unhex(v[k].as_str().unwrap())
    }

    fn key_gen() -> (serde_json::Value, serde_json::Value) {
        (
            acvp("keyGen.prompt.json", "389df2af8131b4d577b837b84097e7489932c713c482825bddb5f7a15d193176"),
            acvp("keyGen.expectedResults.json", "e58c13ad7dc3b46068e55da83f6a3052fb0ddbe910ee29651dff7b44a00cc471"),
        )
    }

    fn encap_decap() -> (serde_json::Value, serde_json::Value) {
        (
            acvp("encapDecap.prompt.json", "a17b71ff8e0963b7bbd39ee30a3b56375fe5b42bf90b12528fae9ebc1a98461e"),
            acvp("encapDecap.expectedResults.json", "b85495a1597cef60274a8262e01a0013a524f2ce8ea10c7880f14b31f4f2e650"),
        )
    }

    fn ek_of(bytes: &[u8]) -> Option<EncapsulationKey<MlKem512>> {
        EncapsulationKey::<MlKem512>::new(&Array::try_from(bytes).ok()?).ok()
    }

    #[allow(deprecated)] // the expanded form of a decapsulation key is what FIPS 203 and the ACVP vectors call `dk`
    fn expanded(dk: &DecapsulationKey<MlKem512>) -> Vec<u8> {
        use ml_kem::ExpandedKeyEncoding;
        dk.to_expanded_bytes().as_slice().to_vec()
    }

    #[allow(deprecated)]
    fn from_expanded(bytes: &[u8]) -> Option<DecapsulationKey<MlKem512>> {
        DecapsulationKey::<MlKem512>::from_expanded(&Array::try_from(bytes).ok()?).ok()
    }

    #[test]
    fn story_24_7_ml_kem_512_sizes_and_the_acvp_vectors() {
        // The sizes, read from the implementation and not from our constants.
        let dk = decapsulation_key(&[5u8; 64]);
        let ek = dk.encapsulation_key();
        let (ct, ss) = ek.encapsulate_deterministic(&[6u8; 32].into());
        assert_eq!(
            (ek.to_bytes().len(), expanded(&dk).len(), ct.len(), ss.len()),
            (800, 1_632, 768, 32),
            "FIPS 203, ML-KEM-512"
        );
        assert_eq!((EK_LEN, DK_LEN, KEM_CT_LEN, KEM_SS_LEN), (800, 1_632, 768, 32));
        assert_eq!((TRAILER_LEN, PAIR_ADDRESS_LEN, CT_LEN, RECIPIENT_TAG_LEN, CHANGE_TAG_LEN), (800, 869, 40, 4, 4));

        let (p, e) = key_gen();
        let kg = cases(&p, &e, 1);
        assert_eq!(kg.len(), 25);
        for (t, want) in kg {
            let dk = decapsulation_key(&[field(&t, "d"), field(&t, "z")].concat());
            assert_eq!(dk.encapsulation_key().to_bytes().as_slice(), field(&want, "ek"), "keyGen ek, tcId {}", t["tcId"]);
            assert_eq!(expanded(&dk), field(&want, "dk"), "keyGen dk, tcId {}", t["tcId"]);
        }

        let (p, e) = encap_decap();
        let enc_cases = cases(&p, &e, 1);
        assert_eq!(enc_cases.len(), 25);
        for (t, want) in enc_cases {
            let ek = ek_of(&field(&t, "ek")).expect("a vector's ek");
            let m: [u8; 32] = field(&t, "m").try_into().unwrap();
            let (c, k) = ek.encapsulate_deterministic(&m.into());
            assert_eq!((c.as_slice().to_vec(), k.as_slice().to_vec()), (field(&want, "c"), field(&want, "k")), "encapsulation, tcId {}", t["tcId"]);
        }
        let dec = cases(&p, &e, 4);
        assert_eq!(dec.len(), 10);
        for (t, want) in dec {
            let dk = from_expanded(&field(&t, "dk")).expect("a vector's dk");
            let k = dk.decapsulate(&Array::try_from(&field(&t, "c")[..]).unwrap());
            assert_eq!(k.as_slice(), field(&want, "k"), "decapsulation (implicit rejection included), tcId {}", t["tcId"]);
        }
        for (tg, key, check) in [
            (7u64, "dk", (|b: &[u8]| from_expanded(b).is_some()) as fn(&[u8]) -> bool),
            (8u64, "ek", (|b: &[u8]| ek_of(b).is_some()) as fn(&[u8]) -> bool),
        ] {
            let all = cases(&p, &e, tg);
            assert_eq!(all.len(), 10);
            let mut verdicts = HashSet::new();
            for (t, want) in all {
                let passed = want["testPassed"].as_bool().unwrap();
                assert_eq!(check(&field(&t, key)), passed, "{key} check, tcId {}", t["tcId"]);
                verdicts.insert(passed);
            }
            assert_eq!(verdicts.len(), 2, "{key}: both a passing and a failing case were run");
        }
    }

    #[test]
    fn story_24_7_two_ml_kem_implementations_agree() {
        use fips203::ml_kem_512 as other;
        use fips203::traits::{Decaps, Encaps, KeyGen, SerDes};
        let (p, e) = key_gen();
        let mut seeds: Vec<[u8; 64]> = cases(&p, &e, 1).iter().map(|(t, _)| [field(t, "d"), field(t, "z")].concat().try_into().unwrap()).collect();
        seeds.extend((0..32).map(|_| random::<64>()));
        for seed in seeds {
            let ours = decapsulation_key(&seed);
            let (their_ek, their_dk) = other::KG::keygen_from_seed(seed[..32].try_into().unwrap(), seed[32..].try_into().unwrap());
            let ek_bytes: [u8; 800] = ours.encapsulation_key().to_bytes().as_slice().try_into().unwrap();
            assert_eq!(their_ek.clone().into_bytes(), ek_bytes);
            assert_eq!(their_dk.clone().into_bytes().to_vec(), expanded(&ours));

            let m = random::<32>();
            let (c, k) = ours.encapsulation_key().encapsulate_deterministic(&m.into());
            let (their_k, their_c) = their_ek.encaps_from_seed(&m);
            let c_bytes: [u8; 768] = c.as_slice().try_into().unwrap();
            assert_eq!(their_c.into_bytes(), c_bytes);
            assert_eq!(their_k.into_bytes().as_slice(), k.as_slice());
            let theirs = |ct: [u8; 768]| their_dk.try_decaps(&other::CipherText::try_from_bytes(ct).unwrap()).unwrap().into_bytes();
            assert_eq!(theirs(c_bytes).as_slice(), k.as_slice());
            // A changed ciphertext: both reject implicitly, with the SAME other key.
            let mut bad = c_bytes;
            bad[usize::from(m[0]) * 3] ^= 1;
            let rejected = ours.decapsulate(&Array::try_from(&bad[..]).unwrap());
            assert_ne!(rejected.as_slice(), k.as_slice());
            assert_eq!(theirs(bad).as_slice(), rejected.as_slice());
            // A coefficient at 0xFFF (above q) is refused by both.
            let mut wrong = ek_bytes;
            wrong[0] = 0xFF;
            wrong[1] |= 0x0F;
            assert!(ek_of(&wrong).is_none() && other::EncapsKey::try_from_bytes(wrong).is_err());
            assert!(ek_of(&ek_bytes).is_some() && other::EncapsKey::try_from_bytes(ek_bytes).is_ok(), "control");
        }
    }

    // ---- the pair address ----------------------------------------------------------------------------------------------------------------------------

    /// The address text of these raw bytes, with a correct checksum.
    fn text_of(body: &[u8]) -> String {
        let sum = Sha256::digest(Sha256::digest(body));
        bs58::encode([body, &sum[..4]].concat()).into_string()
    }

    fn body_of(a: &PairAddress, version: u8) -> Vec<u8> {
        [&[version][..], &a.pk, &a.pk_d, &a.ek].concat()
    }

    fn refused(s: &str, why: &str) {
        match PairAddress::from_text(s) {
            Err(KeyError::BadAddress(got)) => assert!(got.contains(why), "refused as {got:?}, wanted {why:?}"),
            other => panic!("wanted a refusal ({why}), got {other:?}"),
        }
    }

    #[test]
    fn story_24_7_the_pair_address_round_trips_and_refuses_a_bad_encapsulation_key() {
        let mut h = Hasher::new().unwrap();
        for (net, version) in [(MainNet, 1u8), (TestNet, 2), (LocalNet, 3)] {
            let a = PairKeys::from_entropy(&[1u8; 32], net, &mut h).unwrap().address().clone();
            let text = a.to_text(net);
            assert!(text.len() <= PAIR_ADDRESS_TEXT_MAX);
            assert_eq!(text, text_of(&body_of(&a, version)));
            assert_eq!(PairAddress::from_text(&text).unwrap(), (a.clone(), net));
            assert_eq!(PairAddress::from_text_for(&format!("  {text}\n"), net).unwrap(), a);
            for other in [MainNet, TestNet, LocalNet].into_iter().filter(|o| *o != net) {
                assert!(matches!(PairAddress::from_text_for(&text, other), Err(KeyError::WrongNetwork { address, wallet }) if address == net && wallet == other));
            }
        }
        // The longest text any valid version can encode fits the bound.
        let mut longest = vec![0xFFu8; PAIR_ADDRESS_LEN];
        longest[0] = 3;
        assert!(bs58::encode(&longest).into_string().len() <= PAIR_ADDRESS_TEXT_MAX);

        let a = who(&mut h, 1).address().clone();
        let good = a.to_text(MainNet);
        refused(&good[..good.len() - 1], "wrong length");
        refused(&format!("{good}1111"), "wrong length");
        refused(&"z".repeat(100_000), "wrong length");
        refused(&good.replacen(&good[10..11], "0", 1), "not base58");
        let mut b = bs58::decode(&good).into_vec().unwrap();
        b[868] ^= 1;
        refused(&bs58::encode(&b).into_string(), "checksum");
        refused(&text_of(&body_of(&a, 9)), "unknown version");

        // FIPS 203's input check: a coefficient at 0xFFF, first and last of the vector, with a CORRECT checksum.
        for (at, low, high) in [(0usize, 0xFFu8, 0x0Fu8), (766, 0xF0, 0xFF)] {
            let mut bad = a.clone();
            bad.ek[at] |= low;
            bad.ek[at + 1] |= high;
            refused(&text_of(&body_of(&bad, 1)), "FIPS 203");
            assert!(handshake(&bad).is_err(), "nothing is encapsulated to it either");
        }
        // The seed `rho` (the last 32 bytes) is not checked by FIPS 203: a change there is a valid, different key. The control for the two refusals above.
        let mut other = a.clone();
        other.ek[799] ^= 1;
        assert_eq!(PairAddress::from_text(&text_of(&body_of(&other, 1))).unwrap().0, other);
        // Every failing encapsulation key of NIST's vectors that has the right length.
        let (p, e) = encap_decap();
        let mut failing = 0;
        for (t, want) in cases(&p, &e, 8) {
            if want["testPassed"] == false {
                if let Ok(ek) = <[u8; 800]>::try_from(field(&t, "ek")) {
                    refused(&text_of(&body_of(&PairAddress { ek, ..a.clone() }, 1)), "FIPS 203");
                    failing += 1;
                }
            }
        }
        assert!(failing > 0, "a failing NIST key was run");
        // `pk` and `pk_d` are held to the running address's checks.
        refused(&text_of(&body_of(&PairAddress { pk: [0xFF; 32], ..a.clone() }, 1)), "canonical");
        refused(&text_of(&body_of(&PairAddress { pk_d: [0xFF; 32], ..a.clone() }, 1)), "pk_d");
    }

    // ---- the handshake -----------------------------------------------------------------------------------------------------------------------------

    fn combined(ss_kem: &[u8], ss_dh: &[u8], ct: &[u8], epk: &[u8], a: &PairAddress) -> [u8; 32] {
        b2("AGC_pair_v1", &[], &[ss_kem, ss_dh, ct, epk, &a.pk, &a.pk_d, &a.ek])
    }

    #[test]
    fn story_24_7_both_sides_derive_one_pair_key_and_any_transcript_byte_changes_it() {
        let mut h = Hasher::new().unwrap();
        let bob = who(&mut h, 2);
        let hs = handshake(bob.address()).unwrap();
        let key = bob.accept(&hs.trailer).unwrap();
        assert_eq!(*key, *hs.pair_key, "the payer and the payee derive one pair key");
        assert_ne!(*who(&mut h, 3).accept(&hs.trailer).unwrap(), *key, "another wallet derives another key");

        // Every byte of the trailer on the payee's side.
        for i in 0..TRAILER_LEN {
            let mut t = hs.trailer;
            t[i] ^= 1;
            if let Ok(other) = bob.accept(&t) {
                assert_ne!(*other, *key, "trailer byte {i}");
            }
        }
        assert!(bob.accept(&hs.trailer[..TRAILER_LEN - 1]).is_err());

        // Every byte of every input of the combiner, and the combiner against its definition.
        let a = bob.address().clone();
        let (ss_kem, ss_dh, ct, epk) = ([1u8; 32], [2u8; 32], [3u8; 768], [4u8; 32]);
        let base = *combine(&ss_kem, &ss_dh, &ct, &epk, &a.pk, &a.pk_d, &a.ek);
        assert_eq!(base, combined(&ss_kem, &ss_dh, &ct, &epk, &a));
        // The seven inputs in the order the combiner takes them.
        let parts: [Vec<u8>; 7] = [ss_kem.to_vec(), ss_dh.to_vec(), ct.to_vec(), epk.to_vec(), a.pk.to_vec(), a.pk_d.to_vec(), a.ek.to_vec()];
        let of = |p: &[Vec<u8>; 7]| {
            *combine(
                p[0][..].try_into().unwrap(),
                p[1][..].try_into().unwrap(),
                p[2][..].try_into().unwrap(),
                p[3][..].try_into().unwrap(),
                p[4][..].try_into().unwrap(),
                p[5][..].try_into().unwrap(),
                p[6][..].try_into().unwrap(),
            )
        };
        assert_eq!(of(&parts), base, "control");
        for which in 0..parts.len() {
            for i in 0..parts[which].len() {
                let mut changed = parts.clone();
                changed[which][i] ^= 1;
                assert_ne!(of(&changed), base, "input {which} byte {i}");
            }
        }
    }

    #[test]
    fn story_24_7_neither_half_alone_gives_the_pair_key() {
        let mut h = Hasher::new().unwrap();
        let entropy = [2u8; 32];
        let bob = who(&mut h, 2);
        let a = bob.address().clone();
        let hs = handshake(&a).unwrap();
        let (epk, ct) = hs.trailer.split_at(EPK_LEN);
        let epk: [u8; 32] = epk.try_into().unwrap();
        let ct: [u8; 768] = ct.try_into().unwrap();

        // The two halves, each worked out here from the wallet's own secrets.
        let ivk = Keys::from_entropy(&entropy, MainNet, &mut h).unwrap();
        let dh = |ivk: &[u8; 32]| {
            use ark_ec::CurveGroup;
            use ark_ff::PrimeField;
            let point = enc::decode_epk(&epk, None).unwrap();
            enc::shared_secret_x(&(*point.get() * ark_grumpkin::Fr::from_be_bytes_mod_order(ivk)).into_affine()).unwrap()
        };
        let kem = |seed: &[u8]| decapsulation_key(seed).decapsulate(&Array::try_from(&ct[..]).unwrap()).as_slice().to_vec();
        let ss_dh = dh(ivk.view_key());
        let ss_kem = kem(&Keys::kem_seed(&entropy, MainNet).unwrap()[..]);
        assert_eq!(combined(&ss_kem, &ss_dh, &ct, &epk, &a), *hs.pair_key, "control: the two halves together give the key");

        let other_dh = dh(Keys::from_entropy(&[9u8; 32], MainNet, &mut h).unwrap().view_key());
        let other_kem = kem(&Keys::kem_seed(&[9u8; 32], MainNet).unwrap()[..]);
        for (name, k, d) in [
            ("the KEM half with another Grumpkin secret", &ss_kem[..], &other_dh[..]),
            ("the Grumpkin half with another KEM secret", &other_kem[..], &ss_dh[..]),
            ("the KEM half with no Grumpkin secret", &ss_kem[..], &[][..]),
            ("the Grumpkin half with no KEM secret", &[][..], &ss_dh[..]),
            ("the KEM half with a zero secret", &ss_kem[..], &[0u8; 32][..]),
            ("the Grumpkin half with a zero secret", &[0u8; 32][..], &ss_dh[..]),
        ] {
            let got = combined(k, d, &ct, &epk, &a);
            assert_ne!(got, *hs.pair_key, "{name}");
            let out = seal_recipient(&mut h, &hs.pair_key, 0, &a.pk, 7, &random(), EPOCH).unwrap();
            assert!(open_recipient(&mut h, &got, 0, &a.pk, &out, EPOCH).unwrap().is_none(), "{name}");
            assert!(open_recipient(&mut h, &hs.pair_key, 0, &a.pk, &out, EPOCH).unwrap().is_some(), "control");
        }
    }

    /// D-900 item 3: whoever recovers `sk` (a note's spend key, or an award's) learns nothing about any ciphertext: the viewing key, the KEM key and the change
    /// secret come from the seed, never from `sk`. The attacker tries every way of making them from the key it has.
    #[test]
    fn story_24_7_sk_alone_opens_no_ciphertext() {
        let mut h = Hasher::new().unwrap();
        let entropy = [2u8; 32];
        let net = MainNet;
        let bob = who(&mut h, 2);
        let a = bob.address().clone();
        let (sk, ivk) = Keys::secrets(&entropy, net).unwrap();
        let sk_c = Keys::award_secret(&entropy, net, &[7u8; 32]).unwrap();

        let (paid, _) = first(&mut h, &a, 50);
        let trailer = paid.trailer.clone().unwrap();
        let change = seal_change(&mut h, bob.change_secret(), &a.pk, 8, &random(), EPOCH).unwrap();

        let labels: Vec<&[u8]> = [Role::Spend, Role::View, Role::Award, Role::Kem, Role::Change].into_iter().map(|r| label(net, r)).collect();
        let (mut kem_seeds, mut ivks, mut changes): (Vec<[u8; 64]>, Vec<[u8; 32]>, Vec<[u8; 32]>) = (Vec::new(), Vec::new(), Vec::new());
        for x in [*sk, *sk_c] {
            kem_seeds.push([x, x].concat().try_into().unwrap());
            ivks.push(x);
            changes.push(x);
            for l in &labels {
                let m = mac(l, &x);
                kem_seeds.push(m);
                ivks.push(m[..32].try_into().unwrap());
                changes.push(m[..32].try_into().unwrap());
            }
        }
        for c in &changes {
            assert!(open_change(&mut h, c, &a.pk, &change, EPOCH).unwrap().is_none(), "the change opened from sk");
        }
        let (epk, ct) = trailer.split_at(EPK_LEN);
        let epk: [u8; 32] = epk.try_into().unwrap();
        let point = enc::decode_epk(&epk, None).unwrap();
        for seed in &kem_seeds {
            let ss_kem = decapsulation_key(seed).decapsulate(&Array::try_from(ct).unwrap());
            for v in &ivks {
                use ark_ec::CurveGroup;
                use ark_ff::PrimeField;
                let ss_dh = enc::shared_secret_x(&(*point.get() * ark_grumpkin::Fr::from_be_bytes_mod_order(v)).into_affine());
                let Some(ss_dh) = ss_dh else { continue };
                let key = combined(ss_kem.as_slice(), &ss_dh, ct, &epk, &a);
                assert!(open_recipient(&mut h, &key, 0, &a.pk, &paid.outputs[0], EPOCH).unwrap().is_none(), "a payment opened from sk");
            }
        }
        // And none of the guesses is a real secret of this wallet.
        let real_kem = Keys::kem_seed(&entropy, net).unwrap();
        assert!(kem_seeds.iter().all(|s| *s != *real_kem));
        assert!(ivks.iter().all(|s| *s != *ivk));
        assert!(changes.iter().all(|s| s != bob.change_secret()));
        // Positive control: the wallet's real keys open both.
        let key = bob.accept(&trailer).unwrap();
        assert_eq!(open_recipient(&mut h, &key, 0, &a.pk, &paid.outputs[0], EPOCH).unwrap().unwrap().value, 50);
        assert_eq!(open_change(&mut h, bob.change_secret(), &a.pk, &change, EPOCH).unwrap().unwrap().value, 8);
    }

    // ---- per output --------------------------------------------------------------------------------------------------------------------------------

    fn xor(a: &[u8], b: &[u8]) -> Vec<u8> {
        a.iter().zip(b).map(|(x, y)| x ^ y).collect()
    }

    /// A restored backup, or a reorganisation, can use a counter twice. The tags then repeat; the keystream must not, because the key binds the commitment.
    #[test]
    fn story_24_7_a_repeated_counter_never_repeats_a_keystream() {
        let mut h = Hasher::new().unwrap();
        let a = who(&mut h, 2).address().clone();
        let key = [8u8; 32];
        for (v1, r1, v2, r2) in [(10u64, [1u8; 32], 99u64, [2u8; 32]), (10, [1; 32], 10, [3; 32]), (10, [1; 32], 11, [1; 32])] {
            let one = seal_recipient(&mut h, &key, 5, &a.pk, v1, &r1, EPOCH).unwrap();
            let two = seal_recipient(&mut h, &key, 5, &a.pk, v2, &r2, EPOCH).unwrap();
            assert_eq!(one.tag, two.tag, "the tag is the counter's, and repeats");
            assert_ne!(one.commitment, two.commitment);
            let plain = |v: u64, r: &[u8; 32]| [&v.to_le_bytes()[..], r].concat();
            let streams = (xor(&one.ciphertext, &plain(v1, &r1)), xor(&two.ciphertext, &plain(v2, &r2)));
            assert_ne!(streams.0, streams.1, "one keystream was used twice");
            assert_ne!(xor(&one.ciphertext, &two.ciphertext), xor(&plain(v1, &r1), &plain(v2, &r2)), "the two plaintexts' XOR is readable");
            assert_ne!(*recipient_key(&key, 5, &one.commitment), *recipient_key(&key, 5, &two.commitment));
        }
        // The change output the same: its key and tag are of its commitment.
        let one = seal_change(&mut h, &key, &a.pk, 10, &[1; 32], EPOCH).unwrap();
        let two = seal_change(&mut h, &key, &a.pk, 10, &[2; 32], EPOCH).unwrap();
        assert_ne!(one.tag, two.tag);
        assert_ne!(*change_key(&key, &one.commitment), *change_key(&key, &two.commitment));
    }

    #[test]
    fn story_24_7_the_change_is_found_with_no_handshake_and_no_counter() {
        let mut h = Hasher::new().unwrap();
        let alice = who(&mut h, 1);
        let bob = who(&mut h, 2);
        let a = alice.address().clone();
        let mut chain = Mem::default();
        let mine = |h: &mut Hasher, v: u64| seal_change(h, alice.change_secret(), &a.pk, v, &random(), EPOCH).unwrap();
        let theirs = seal_change(&mut h, bob.change_secret(), &bob.address().pk, 5, &random(), EPOCH).unwrap();
        // The change in either slot, beside another output.
        let c1 = mine(&mut h, 11);
        let c2 = mine(&mut h, 22);
        chain.mine(vec![tx(None, vec![c1, theirs.clone()])]);
        chain.mine(vec![tx(None, vec![theirs.clone(), c2])]);
        // A sweep's zero change is sealed under a secret nobody holds.
        let thrown = seal_change_nobody_holds(&mut h, &a.pk, 0, &random(), EPOCH).unwrap();
        assert!(open_change(&mut h, alice.change_secret(), &a.pk, &thrown, EPOCH).unwrap().is_none());
        chain.mine(vec![tx(None, vec![thrown])]);

        let found = scanned(&mut h, &alice, &mut chain);
        assert_eq!(values(&found), vec![11, 22]);
        assert!(found.notes().iter().all(|f| f.by == FoundBy::Change));
        assert!(found.pairs().is_empty(), "no handshake and no counter");
        assert_eq!(values(&scanned(&mut h, &bob, &mut chain)), vec![5], "and each wallet finds only its own");
        // The note found is one this wallet can spend: it is the commitment on the chain, to its own pk.
        let n = &found.notes()[0].note;
        assert_eq!((n.pk, h.note(&n.pk, n.amount, &n.r, n.stamp).unwrap()), (a.pk, n.commitment));
    }

    #[test]
    fn story_24_7_every_handshake_draws_fresh_randomness() {
        let mut h = Hasher::new().unwrap();
        let a = who(&mut h, 2).address().clone();
        let (mut epks, mut cts, mut keys) = (HashSet::new(), HashSet::new(), HashSet::new());
        for _ in 0..64 {
            let hs = handshake(&a).unwrap();
            assert!(epks.insert(hs.trailer[..EPK_LEN].to_vec()), "an epk repeated");
            assert!(cts.insert(hs.trailer[EPK_LEN..].to_vec()), "an encapsulation repeated");
            assert!(keys.insert(*hs.pair_key), "a pair key repeated");
        }
        // Control: chosen randomness does repeat, so the sets above can tell.
        let fixed = |a: &PairAddress| handshake_chosen(a, &[3; 32], &[4; 32]).unwrap().trailer;
        assert_eq!(fixed(&a), fixed(&a));
        // The deterministic encapsulation is in one place, under the test feature, and nothing that ships calls it.
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut uses = Vec::new();
        // Every source file under `src`, subdirectories included (Story 24.7a P7b: `src/evidence/` is one; `read_dir` of `src` alone met it as a "file" and failed to read it).
        fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    rust_files(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push(path);
                }
            }
        }
        let mut files = Vec::new();
        rust_files(&src, &mut files);
        files.sort();
        for path in files {
            let text = std::fs::read_to_string(&path).unwrap();
            for (i, line) in text.lines().enumerate() {
                if line.contains("encapsulate_deterministic") && !line.trim_start().starts_with("//") {
                    let before: Vec<&str> = text.lines().take(i).collect();
                    let of_fn = before.iter().rposition(|l| l.contains("fn ")).unwrap();
                    assert!(before[of_fn].contains("handshake_chosen"), "{path:?}:{}", i + 1);
                    assert_eq!(before[of_fn - 1].trim(), "#[cfg(feature = \"test-esk\")]", "{path:?}:{}", i + 1);
                    uses.push(path.file_name().unwrap().to_owned());
                }
            }
        }
        assert_eq!(uses, vec![std::ffi::OsString::from("pair.rs")]);
    }

    // ---- the payee's state -----------------------------------------------------------------------------------------------------------------------

    #[test]
    fn story_24_7_a_counter_advances_only_on_a_commitment_match() {
        let mut h = Hasher::new().unwrap();
        let bob = who(&mut h, 2);
        let a = bob.address().clone();
        let mut chain = Mem::default();
        let (paid, key) = first(&mut h, &a, 1);
        chain.mine(vec![paid]);
        // An output with the right tag and a commitment that does not open: anyone who has seen a tag can make one.
        let forged = |h: &mut Hasher, n: u64| {
            let mut out = seal_recipient(h, &[0u8; 32], n, &a.pk, 3, &random(), EPOCH).unwrap();
            out.tag = recipient_tag(&key, n);
            tx(None, vec![out])
        };
        let f5 = forged(&mut h, 5);
        let f32 = forged(&mut h, WINDOW);
        chain.mine(vec![f5, f32]);
        let mut p = scanned(&mut h, &bob, &mut chain);
        assert_eq!((values(&p), p.pairs()[0].highest, p.pairs()[0].idle), (vec![1], 0, true), "a tag alone advances nothing");

        // A real one advances.
        let r3 = repeat(&mut h, &a, &key, 3, 3);
        chain.mine(vec![r3]);
        p.sync(&mut h, &mut chain).unwrap();
        assert_eq!((p.pairs()[0].highest, p.pairs()[0].idle), (3, false));
        // The window is W past the highest MATCHED counter: a forged tag at its edge does not move it, and one past it is not seen.
        let edge = forged(&mut h, 3 + WINDOW);
        let beyond = repeat(&mut h, &a, &key, 3 + WINDOW + 1, 4);
        chain.mine(vec![edge, beyond]);
        p.sync(&mut h, &mut chain).unwrap();
        assert_eq!((values(&p), p.pairs()[0].highest), (vec![1, 3], 3));
        // A real one at the edge is found and moves the window.
        let at_edge = repeat(&mut h, &a, &key, 3 + WINDOW, 5);
        let next = repeat(&mut h, &a, &key, 3 + 2 * WINDOW, 6);
        chain.mine(vec![at_edge, next]);
        p.sync(&mut h, &mut chain).unwrap();
        assert_eq!((values(&p), p.pairs()[0].highest), (vec![1, 3, 5, 6], 3 + 2 * WINDOW));

        // The payer's side of the window: a repeat only once the handshake is CONFIRM_DEPTH deep, and never more than W - 1 past the last confirmed counter.
        let mut chain = Mem::default();
        let mut payer = Payer::new();
        let pay = |h: &mut Hasher, payer: &mut Payer| payer.pay(h, &a, 1, &random(), EPOCH).unwrap();
        let o = pay(&mut h, &mut payer);
        chain.mine(vec![tx(o.trailer.as_ref().map(|t| &t[..]), vec![o.output])]);
        chain.empty(CONFIRM_DEPTH - 2);
        let mut early = payer.clone();
        early.sync(&mut chain).unwrap();
        assert!(pay(&mut h, &mut early).trailer.is_some(), "one block short of the depth: a new handshake");
        chain.empty(1);
        payer.sync(&mut chain).unwrap();
        for n in 1..WINDOW {
            let o = pay(&mut h, &mut payer);
            assert_eq!((o.counter, o.trailer.is_none()), (n, true));
        }
        let o = pay(&mut h, &mut payer);
        assert_eq!((o.counter, o.trailer.is_some()), (0, true), "W - 1 unconfirmed repeats: the next payment makes a new handshake");
        assert_eq!(payer.pair_count(), 2);
        // A reorganisation that drops the handshake takes the confirmation with it.
        let mut again = Payer::new();
        let o = again.pay(&mut h, &a, 1, &random(), EPOCH).unwrap();
        let mut chain = Mem::default();
        chain.mine(vec![tx(o.trailer.as_ref().map(|t| &t[..]), vec![o.output])]);
        chain.empty(CONFIRM_DEPTH - 1);
        again.sync(&mut chain).unwrap();
        let mut kept = again.clone();
        assert!(pay(&mut h, &mut kept).trailer.is_none(), "control: confirmed");
        again.rewind(0);
        assert!(pay(&mut h, &mut again).trailer.is_some(), "no longer confirmed");
    }

    #[test]
    fn story_24_7_a_handshake_seen_twice_changes_nothing() {
        let mut h = Hasher::new().unwrap();
        let bob = who(&mut h, 2);
        let a = bob.address().clone();
        let (paid, key) = first(&mut h, &a, 9);
        let r1 = repeat(&mut h, &a, &key, 1, 10);
        let mut chain = Mem::default();
        chain.mine(vec![paid.clone()]);
        chain.mine(vec![r1]);
        let mut p = scanned(&mut h, &bob, &mut chain);
        let before = (p.notes(), p.pairs());
        let content_before = pair_content(&p);
        assert_eq!((content_before.0.len(), content_before.1.len()), (2, 1), "two notes, one pair");
        // The whole transaction again, and its trailer on somebody else's outputs: nothing changes, the ids included.
        let stranger = seal_recipient(&mut h, &[1u8; 32], 0, &a.pk, 3, &random(), EPOCH).unwrap();
        chain.mine(vec![paid.clone(), tx(paid.trailer.as_deref(), vec![stranger])]);
        p.sync(&mut h, &mut chain).unwrap();
        assert_eq!((p.notes(), p.pairs()), before);
        // A reorganisation that mines it again: the same notes, once each, found by the same pair. ⭐ D-917 (DW-2289): compared by CONTENT, never by id. Pair ids
        // are monotonic: the reorganisation drops the pair and the handshake mined again makes a NEW one, because a kept note may name a removed pair
        // (`look_backwards`, `keep_idle_bound`) and a reused id would make it name the wrong one.
        let seen_before: Vec<u64> = pair_ids(&p);
        p.rewind(0);
        assert!(p.notes().is_empty());
        p.sync(&mut h, &mut chain).unwrap();
        let content_after = pair_content(&p);
        assert_eq!((content_after.0.len(), content_after.1.len()), (content_before.0.len(), content_before.1.len()), "equal counts");
        assert_eq!(content_after, content_before, "the same notes (commitment, amount, height, counter, the finding pair's key) and the same pair");
        let live: Vec<u64> = p.pairs().iter().map(|i| i.pair).collect();
        for f in p.notes() {
            let FoundBy::Pair { pair, .. } = f.by else { panic!("still a pair's note: {:?}", f.by) };
            assert!(live.contains(&pair) || seen_before.contains(&pair), "a note names a live pair or one that existed: {pair}");
        }
        // Ids never repeat: every id learned again is greater than every id seen before.
        let max_before = *seen_before.iter().max().expect("ids were seen");
        for id in pair_ids(&p) {
            assert!(id > max_before, "a re-learned id {id} is not greater than {max_before}, an id seen before");
        }
        assert_eq!(p.bad_trailers(), 0);
    }

    /// Every pair id the payee names: its live pairs and the pairs its notes were found by.
    fn pair_ids(p: &Payee) -> Vec<u64> {
        let mut v: Vec<u64> = p.pairs().iter().map(|i| i.pair).collect();
        v.extend(p.notes().iter().filter_map(|f| match f.by {
            FoundBy::Pair { pair, .. } => Some(pair),
            _ => None,
        }));
        v.sort_unstable();
        v.dedup();
        v
    }

    /// D-917 (DW-2289): a payee's state by CONTENT, with no pair id in it. Notes: commitment, amount, height, and for a pair's note its counter and the KEY of the
    /// pair that found it (`None` for any other note). Pairs: key, `highest`, `since`, `idle` and `first_value`, ordered by key. The keys and `first_value` are read
    /// from the snapshot the wallet file keeps (its records name each pair's id beside them).
    #[allow(clippy::type_complexity)]
    fn pair_content(p: &Payee) -> (Vec<(String, u64, u64, Option<(u64, String)>)>, Vec<(String, u64, u64, bool, u64)>) {
        let snap = serde_json::to_value(p.snapshot()).unwrap();
        let recs = snap["pairs"].as_array().expect("the snapshot's pairs").clone();
        let rec = |id: u64| recs.iter().find(|r| r["pair"].as_u64() == Some(id)).unwrap_or_else(|| panic!("pair {id} is in the snapshot")).clone();
        let key = |id: u64| rec(id)["key"].as_str().expect("a key").to_string();
        let notes = p
            .notes()
            .iter()
            .map(|f| {
                let by = match f.by {
                    FoundBy::Pair { pair, counter } => Some((counter, key(pair))),
                    _ => None,
                };
                (format!("{:?}", f.note.commitment), f.note.amount, f.height, by)
            })
            .collect();
        let mut pairs: Vec<(String, u64, u64, bool, u64)> = p
            .pairs()
            .iter()
            .map(|i| {
                let r = rec(i.pair);
                assert_eq!((r["highest"].as_u64(), r["since"].as_u64()), (Some(i.highest), Some(i.since)), "the snapshot and the payee agree");
                (key(i.pair), i.highest, i.since, i.idle, r["first_value"].as_u64().expect("first_value"))
            })
            .collect();
        pairs.sort();
        (notes, pairs)
    }

    #[test]
    fn story_24_7_past_counters_are_still_matched_and_may_repeat() {
        let mut h = Hasher::new().unwrap();
        let bob = who(&mut h, 2);
        let a = bob.address().clone();
        let (paid, key) = first(&mut h, &a, 100);
        let mut chain = Mem::default();
        chain.mine(vec![paid]);
        let r5 = repeat(&mut h, &a, &key, 5, 105);
        chain.mine(vec![r5]);
        let mut p = scanned(&mut h, &bob, &mut chain);
        // Counters below the highest, one of them twice (a restored backup, or a reorganisation): each is a note.
        let late = repeat(&mut h, &a, &key, 2, 102);
        let again = repeat(&mut h, &a, &key, 2, 202);
        let five = repeat(&mut h, &a, &key, 5, 205);
        let zero = repeat(&mut h, &a, &key, 0, 200);
        chain.mine(vec![late, again, five, zero]);
        p.sync(&mut h, &mut chain).unwrap();
        assert_eq!(values(&p), vec![100, 102, 105, 200, 202, 205]);
        assert_eq!(counters(&p), vec![0, 0, 2, 2, 5, 5]);
        assert_eq!(p.pairs()[0].highest, 5, "a past counter moves nothing back");
        assert_eq!(values(&scanned(&mut h, &bob, &mut chain)), values(&p), "and a restore agrees");
    }

    #[test]
    fn story_24_7_one_tag_may_belong_to_many_pairs() {
        let mut h = Hasher::new().unwrap();
        let bob = who(&mut h, 2);
        let a = bob.address().clone();
        // Two pair keys whose counter-1 tags are equal: a birthday search over 4-byte tags.
        let mut seen: HashMap<[u8; 4], [u8; 32]> = HashMap::new();
        let (one, two) = (0u64..)
            .find_map(|i| {
                let k = b2("test_pairs", &[], &[&i.to_le_bytes()]);
                seen.insert(recipient_tag(&k, 1), k).map(|first| (first, k))
            })
            .unwrap();
        assert!(one != two && recipient_tag(&one, 1) == recipient_tag(&two, 1));
        let mut p = Payee::new(bob.clone());
        let (first_pair, second_pair) = (p.watch_pair_for_test(one, 1), p.watch_pair_for_test(two, 1));
        let from_two = repeat(&mut h, &a, &PairKey::new(two), 1, 20);
        let from_one = repeat(&mut h, &a, &PairKey::new(one), 1, 10);
        assert_eq!(from_one.outputs[0].tag, from_two.outputs[0].tag);
        let mut chain = Mem::default();
        chain.mine(vec![from_two]);
        chain.mine(vec![from_one]);
        p.sync(&mut h, &mut chain).unwrap();
        let by: Vec<(u64, FoundBy)> = p.notes().into_iter().map(|f| (f.note.amount, f.by)).collect();
        assert_eq!(
            by,
            vec![(20, FoundBy::Pair { pair: second_pair, counter: 1 }), (10, FoundBy::Pair { pair: first_pair, counter: 1 })],
            "each output is the pair's whose commitment opens, whichever is tried first"
        );
    }

    #[test]
    fn story_24_7_a_bad_trailer_is_skipped_and_the_scan_goes_on() {
        let mut h = Hasher::new().unwrap();
        let bob = who(&mut h, 2);
        let a = bob.address().clone();
        let (good, key) = first(&mut h, &a, 42);
        let trailer = good.trailer.clone().unwrap();
        let junk = good.outputs.clone();
        let mut bad_point = trailer.clone();
        bad_point[..EPK_LEN].fill(0xFF);
        let mut unreadable: Vec<Vec<u8>> = vec![Vec::new(), trailer[..799].to_vec(), [&trailer[..], &[0]].concat(), bad_point];
        unreadable.push(vec![0xFF; TRAILER_LEN]);
        let mut chain = Mem::default();
        let stranger = seal_recipient(&mut h, &[1u8; 32], 0, &a.pk, 3, &random(), EPOCH).unwrap();
        let n = unreadable.len() as u64;
        chain.mine(unreadable.iter().map(|t| tx(Some(t), vec![stranger.clone()])).collect());
        // A readable trailer with a random ciphertext (ML-KEM's implicit rejection), and one made for another wallet: neither is a pair, neither is "bad".
        let mut random_ct = trailer.clone();
        random_ct[EPK_LEN..].copy_from_slice(&random::<768>());
        let other = who(&mut h, 3).address().clone();
        let (not_ours, _) = first(&mut h, &other, 7);
        chain.mine(vec![tx(Some(&random_ct), junk), not_ours, good]);
        let later = repeat(&mut h, &a, &key, 1, 43);
        chain.mine(vec![later]);
        let p = scanned(&mut h, &bob, &mut chain);
        assert_eq!(p.bad_trailers(), n);
        assert_eq!(p.pairs().len(), 1);
        assert_eq!(values(&p), vec![42, 43]);
    }

    #[test]
    fn story_24_7_idle_pairs_are_bounded() {
        assert_eq!(MAX_IDLE_PAIRS, 10_000);
        let mut h = Hasher::new().unwrap();
        let bob = who(&mut h, 2);
        let a = bob.address().clone();
        let mut chain = Mem::default();
        let mut keys = Vec::new();
        // Handshake notes of these values, one a block: the two worth 10 are the least.
        for v in [50u64, 10, 40, 10, 60] {
            let (paid, key) = first(&mut h, &a, v);
            chain.mine(vec![paid]);
            keys.push(key);
        }
        let mut p = Payee::with_idle_bound(bob.clone(), 3);
        p.sync(&mut h, &mut chain).unwrap();
        let since = |p: &Payee| p.pairs().iter().map(|x| x.since).collect::<Vec<_>>();
        assert_eq!((since(&p), p.forgotten_pairs()), (vec![1, 3, 5], 2), "the least valuable are forgotten first");
        assert_eq!(values(&p), vec![10, 10, 40, 50, 60], "a forgotten pair's note stays");
        // Equal values: the older goes.
        let (paid, _) = first(&mut h, &a, 40);
        chain.mine(vec![paid]);
        p.sync(&mut h, &mut chain).unwrap();
        assert_eq!((since(&p), p.forgotten_pairs()), (vec![1, 5, 6], 3));
        // A pair that has paid again is not idle: the bound no longer reaches it, however little its first note was worth.
        let r = repeat(&mut h, &a, &keys[0], 1, 1);
        chain.mine(vec![r]);
        for v in [70u64, 80, 90] {
            let (paid, _) = first(&mut h, &a, v);
            chain.mine(vec![paid]);
        }
        p.sync(&mut h, &mut chain).unwrap();
        assert_eq!(p.pairs().iter().filter(|x| x.idle).count(), 3);
        assert!(since(&p).contains(&1), "the active pair is kept beside the three idle ones");
        // A repeat under a forgotten pair is not found by this payee, and is by a scan from the start with a larger bound.
        let lost = repeat(&mut h, &a, &keys[1], 1, 11);
        chain.mine(vec![lost]);
        p.sync(&mut h, &mut chain).unwrap();
        assert!(!values(&p).contains(&11));
        assert!(values(&scanned(&mut h, &bob, &mut chain)).contains(&11));
    }

    #[test]
    fn story_24_7_a_repeat_mined_before_its_handshake_is_found() {
        let mut h = Hasher::new().unwrap();
        let bob = who(&mut h, 2);
        let a = bob.address().clone();
        // The same block, and an earlier block; a payee that saw the earlier block before the handshake existed, and one that restores.
        let (paid, key) = first(&mut h, &a, 1);
        let r1 = repeat(&mut h, &a, &key, 1, 2);
        let mut chain = Mem::default();
        chain.mine(vec![r1.clone(), paid.clone()]);
        assert_eq!(values(&scanned(&mut h, &bob, &mut chain)), vec![1, 2], "the same block");

        let mut chain = Mem::default();
        chain.mine(vec![r1]);
        let mut live = scanned(&mut h, &bob, &mut chain);
        assert!(live.notes().is_empty());
        chain.mine(vec![paid.clone()]);
        live.sync(&mut h, &mut chain).unwrap();
        assert_eq!(values(&live), vec![1, 2]);
        assert_eq!(values(&scanned(&mut h, &bob, &mut chain)), vec![1, 2]);

        // Two before the handshake, the higher one first and beyond the first window: found once the lower one has moved it.
        let high = repeat(&mut h, &a, &key, 40, 40);
        let low = repeat(&mut h, &a, &key, 20, 20);
        let mut chain = Mem::default();
        chain.mine(vec![high]);
        chain.mine(vec![low]);
        chain.mine(vec![paid.clone()]);
        let p = scanned(&mut h, &bob, &mut chain);
        assert_eq!((counters(&p), p.pairs()[0].highest), (vec![0, 20, 40], 40));

        // The look-back is LOOKBACK blocks and no more.
        for (gap, want) in [(LOOKBACK, vec![1u64, 2]), (LOOKBACK + 1, vec![1])] {
            let r = repeat(&mut h, &a, &key, 1, 2);
            let mut chain = Mem::default();
            chain.mine(vec![r]);
            chain.empty(gap - 1);
            assert_eq!(chain.mine(vec![paid.clone()]), 1 + gap);
            assert_eq!(values(&scanned(&mut h, &bob, &mut chain)), want, "{gap} blocks before the handshake");
        }
    }

    // ---- a restore ---------------------------------------------------------------------------------------------------------------------------------

    /// Pays through a [`Payer`] and mines it with the payer's own change.
    fn send(h: &mut Hasher, chain: &mut Mem, payer: &mut Payer, from: &PairKeys, to: &PairAddress, value: u64) -> Outgoing {
        let o = payer.pay(h, to, value, &random(), EPOCH).unwrap();
        let change = seal_change(h, from.change_secret(), &from.address().pk, value + 1_000, &random(), EPOCH).unwrap();
        chain.mine(vec![tx(o.trailer.as_ref().map(|t| &t[..]), vec![o.output.clone(), change])]);
        o
    }

    fn confirm(chain: &mut Mem, payer: &mut Payer) {
        chain.empty(CONFIRM_DEPTH);
        payer.sync(chain).unwrap();
    }

    #[test]
    fn story_24_7_a_restore_from_the_seed_finds_every_note() {
        let mut h = Hasher::new().unwrap();
        let entropy = [2u8; 32];
        let bob = who(&mut h, 2);
        let (alice, carol) = (who(&mut h, 1), who(&mut h, 3));
        let (mut from_alice, mut from_carol) = (Payer::new(), Payer::new());
        let mut chain = Mem::default();
        let mut live = Payee::new(bob.clone());
        for v in 0..6u64 {
            let o = send(&mut h, &mut chain, &mut from_alice, &alice, bob.address(), 10 + v);
            assert_eq!((o.counter, o.trailer.is_some()), (v, v == 0), "one handshake, then repeats");
            confirm(&mut chain, &mut from_alice);
            if v % 2 == 0 {
                send(&mut h, &mut chain, &mut from_carol, &carol, bob.address(), 100 + v);
                confirm(&mut chain, &mut from_carol);
            }
            live.sync(&mut h, &mut chain).unwrap();
        }
        // Bob pays too: his change comes back to him.
        let mut from_bob = Payer::new();
        send(&mut h, &mut chain, &mut from_bob, &bob, alice.address(), 5);
        live.sync(&mut h, &mut chain).unwrap();

        // The restore: the phrase, nothing else.
        let phrase = Keys::phrase(&entropy).unwrap();
        let restored_entropy = Keys::entropy_from_phrase(&phrase).unwrap();
        let restored_keys = PairKeys::from_entropy(&restored_entropy, MainNet, &mut h).unwrap();
        let restored = scanned(&mut h, &restored_keys, &mut chain);
        assert_eq!(values(&restored), vec![10, 11, 12, 13, 14, 15, 100, 102, 104, 1_005]);
        let commitments = |p: &Payee| p.notes().iter().map(|f| (f.note.commitment, f.height)).collect::<Vec<_>>();
        assert_eq!(commitments(&restored), commitments(&live));
        // And each payer's own change, by the change secret alone.
        assert_eq!(values(&scanned(&mut h, &carol, &mut chain)), vec![1_100, 1_102, 1_104]);
    }

    #[test]
    fn story_24_7_a_restore_from_an_old_backup_reuses_no_tag() {
        let mut h = Hasher::new().unwrap();
        let (alice, bob) = (who(&mut h, 1), who(&mut h, 2));
        let to = bob.address().clone();
        let mut chain = Mem::default();
        let mut payer = Payer::new();
        let paid = send(&mut h, &mut chain, &mut payer, &alice, &to, 1);
        confirm(&mut chain, &mut payer);
        let backup = payer.clone();
        let after = send(&mut h, &mut chain, &mut payer, &alice, &to, 2);
        assert_eq!(after.counter, 1);
        confirm(&mut chain, &mut payer);

        // Negative control: the backup used as it is repeats the counter, and the tag with it.
        let mut stale = backup.clone();
        stale.sync(&mut chain).unwrap();
        let reused = stale.pay(&mut h, &to, 3, &random(), EPOCH).unwrap();
        assert_eq!((reused.counter, reused.output.tag), (1, after.output.tag), "without the rule a tag is reused");

        // The rule (D-901 item 3): a restore discards the pair keys, so the next payment is a new handshake.
        let mut restored = backup.clone();
        restored.discard_pairs();
        assert_eq!(restored.pair_count(), 0);
        restored.sync(&mut chain).unwrap();
        let mut used: HashSet<[u8; 4]> = chain.tags().into_iter().collect();
        let new = send(&mut h, &mut chain, &mut restored, &alice, &to, 3);
        assert!(new.trailer.is_some() && new.trailer != paid.trailer);
        assert!(used.insert(new.output.tag), "no tag of the chain is used again");
        confirm(&mut chain, &mut restored);
        let next = send(&mut h, &mut chain, &mut restored, &alice, &to, 4);
        assert_eq!((next.counter, next.trailer.is_none()), (1, true));
        assert!(used.insert(next.output.tag));
        assert_ne!(next.output.tag, after.output.tag, "the new pair's counter 1 is not the old pair's");
        // The payee finds all of them, under two pairs.
        let p = scanned(&mut h, &bob, &mut chain);
        assert_eq!((values(&p), p.pairs().len()), (vec![1, 2, 3, 4], 2));
    }

    // ---- known answers and the networks ------------------------------------------------------------------------------------------------------------

    struct Answer {
        net: Network,
        name: &'static str,
        pk: &'static str,
        ek_sha: &'static str,
        address_sha: &'static str,
        trailer_sha: &'static str,
        pair_key: &'static str,
        commitment: &'static str,
        out_ct: &'static str,
        out_tag: &'static str,
        change_ct: &'static str,
        change_tag: &'static str,
    }

    /// Entropy `00 01 .. 1f`; handshake randomness `esk = [3; 32]` (little-endian), `m = [4; 32]`; value 12345, `rseed = [9; 32]`, epoch 6, counter 1.
    const ANSWERS: [Answer; 3] = [
        Answer {
            net: MainNet,
            name: "main",
            pk: "0a17d61eb14e6ff98203cee0412325956c4cbbab4d6364fdaceebca50e736144",
            ek_sha: "58ca94d690b3f5395e54d4a96ba0c3791dffb21bfba35c469c93792ceb4cea33",
            address_sha: "4941cc0128fe7c047ab63acb0b0dd125402bf9717928d56f8f7b40ee88c9e6e7",
            trailer_sha: "462a79ac7cdaacc143782b25119913fdcbf0c762cb8dc98ed70d2e97713a4f52",
            pair_key: "65e2791904047cfe2035f20809b01f74971eca99e5d8c072ee96445a8ef89b17",
            commitment: "0722509bc60b101b19ba8101616350a3cc8c128d8aed0ee4ace55e16a5eb455a",
            out_ct: "ef54537ad2a821c44e907f3c28819d6d14bd84189a605906f2c1578643b2e2dc5297ef223319c3a3",
            out_tag: "582ad801",
            change_ct: "033795340ed5ac513d67c8fd3a649049bf6588f5670fcfca391419773256db4973c13c10db2ffcf6",
            change_tag: "d79dc314",
        },
        Answer {
            net: TestNet,
            name: "test",
            pk: "2e2c7659c76567983ec8d368a24c9c87c0e04fe5f1abc81d3fdee67ec3faec00",
            ek_sha: "c22013865889582d90f4c2c557f793bb51275dee7c8f3e2d348957acbbbbc71c",
            address_sha: "f4c08832e5c0eb832ae99fed3fecd327d1554daf06e1e16c1df6e21ca92a8230",
            trailer_sha: "30f631fa3ddf0daf375709f332b865e853550834459520dba96fbed4722ef22b",
            pair_key: "84553a5777326f40f15a76aa26ffcda2951cb6ce572347ed6064e453343854c4",
            commitment: "046c41a6353686db3da64739d6a57ab83451457313ec28db22417673479bd5fc",
            out_ct: "17677b08092b23a6c08a986db6d38b9fa8a2aca1e24e582e55f2dcf0176fda8c5f19477dd91c7111",
            out_tag: "e91dd8da",
            change_ct: "9c08c97eca5ef2289d136234b325b4624fe3c3fd56a9007823aeae1390fb2868e7b7e09228991dae",
            change_tag: "6207c30a",
        },
        Answer {
            net: LocalNet,
            name: "local",
            pk: "139ce16ad5e3172cd2dd8111a67bf30c19a053c17be476b335b017664da6166b",
            ek_sha: "156fe342ed1d9aa74410c64f19a5522e29865f08d2d33a831c80b320967246f4",
            address_sha: "29493b07e67d25b4f2287c3368e29ccbc62e3eae383c4a8eed18b47d902f7811",
            trailer_sha: "a51d0ee0c5995d8b659d9e30c88bf83f55b95259661744908b1d728e09cdbc13",
            pair_key: "487dc3c6d95081b471716029e371df519ef086e83f490133afec83bc2f0f0e28",
            commitment: "061dcbb50d3be1f3960c1349137eba243ee850f61accc0fb69c9d784edad1c4c",
            out_ct: "d7fcfa24205b61e31ab4e223a80e805b28d6501529eb38ae61098247fb5b527b664678ec7e02133f",
            out_tag: "5059dc7b",
            change_ct: "bc68a3e594e0185f239e39167ab9c5277321f81f02553e7f571f53862cf0eeb15ef4d2399ac0fa6f",
            change_tag: "67b3baf3",
        },
    ];

    /// The derivations and the per-output bytes, pinned, and each recomputed here from the document's formulas with HMAC and BLAKE2b directly.
    #[test]
    fn story_24_7_known_answers() {
        let mut h = Hasher::new().unwrap();
        let entropy: Vec<u8> = (0u8..32).collect();
        let seed = bip39_seed(&entropy);
        for want in ANSWERS {
            let net = want.net;
            let kem_seed = mac(format!("AGC/v1/wallet/{}/kem", want.name).as_bytes(), &seed);
            let change_secret = mac(format!("AGC/v1/wallet/{}/change", want.name).as_bytes(), &seed)[..32].to_vec();
            assert_eq!(*Keys::kem_seed(&entropy, net).unwrap(), kem_seed);
            assert_eq!(Keys::change_secret(&entropy, net).unwrap().to_vec(), change_secret);

            let keys = PairKeys::from_entropy(&entropy, net, &mut h).unwrap();
            let a = keys.address().clone();
            assert_eq!(hx(&a.pk), want.pk, "{net:?}");
            assert_eq!(a.ek.to_vec(), decapsulation_key(&kem_seed).encapsulation_key().to_bytes().as_slice());
            assert_eq!(keys.change_secret().to_vec(), change_secret);
            assert_eq!(sha(&a.ek), want.ek_sha, "{net:?}");
            assert_eq!(sha(a.to_text(net).as_bytes()), want.address_sha, "{net:?}");

            let hs = handshake_chosen(&a, &[3; 32], &[4; 32]).unwrap();
            assert_eq!(sha(&hs.trailer), want.trailer_sha, "{net:?}");
            assert_eq!(hx(&hs.pair_key[..]), want.pair_key, "{net:?}");
            assert_eq!(*keys.accept(&hs.trailer).unwrap(), *hs.pair_key);

            let rseed = [9u8; 32];
            let plain = [&12_345u64.to_le_bytes()[..], &rseed].concat();
            let n = 1u64.to_le_bytes();
            let stream = |key: &[u8; 32]| Params::new().hash_length(64).personal(b"AGC_note_ks2").key(key).hash(b"").as_bytes()[..40].to_vec();

            let out = seal_recipient(&mut h, &hs.pair_key, 1, &a.pk, 12_345, &rseed, EPOCH).unwrap();
            assert_eq!((hx(&out.commitment).as_str(), hx(&out.ciphertext).as_str(), hx(&out.tag).as_str()), (want.commitment, want.out_ct, want.out_tag), "{net:?}");
            let key = b2("AGC_pair_key", &[], &[&hs.pair_key[..], &n, &out.commitment]);
            assert_eq!(out.ciphertext.to_vec(), xor(&plain, &stream(&key)));
            assert_eq!(out.tag, b2("AGC_pair_tag", &[], &[&hs.pair_key[..], &n])[..4]);

            let chg = seal_change(&mut h, keys.change_secret(), &a.pk, 12_345, &rseed, EPOCH).unwrap();
            assert_eq!((hx(&chg.ciphertext).as_str(), hx(&chg.tag).as_str()), (want.change_ct, want.change_tag), "{net:?}");
            let key = b2("AGC_chg_key", &change_secret, &[&chg.commitment]);
            assert_eq!(chg.ciphertext.to_vec(), xor(&plain, &stream(&key)));
            assert_eq!(chg.tag, b2("AGC_chg_tag", &change_secret, &[&chg.commitment])[..4]);
        }
    }

    /// D-902 (DW-1690): one seed gives three unrelated wallets, MainNet's included in the move.
    #[test]
    fn story_24_7_each_network_derives_its_own_keys() {
        let mut h = Hasher::new().unwrap();
        let entropy: Vec<u8> = (0u8..32).collect();
        let mut seen: HashSet<Vec<u8>> = HashSet::new();
        let mut labels = HashSet::new();
        for (net, name) in [(MainNet, "main"), (TestNet, "test"), (LocalNet, "local")] {
            for (role, word) in [(Role::Spend, "spend"), (Role::View, "view"), (Role::Award, "award"), (Role::Kem, "kem"), (Role::Change, "change")] {
                assert_eq!(label(net, role), format!("AGC/v1/wallet/{name}/{word}").as_bytes());
                assert!(labels.insert(label(net, role)));
            }
            let (sk, ivk) = Keys::secrets(&entropy, net).unwrap();
            let keys = Keys::from_entropy(&entropy, net, &mut h).unwrap();
            let pair = PairKeys::from_entropy(&entropy, net, &mut h).unwrap();
            for (what, bytes) in [
                ("sk", sk.to_vec()),
                ("ivk", ivk.to_vec()),
                ("sk_C", Keys::award_secret(&entropy, net, &[7; 32]).unwrap().to_vec()),
                ("kem seed", Keys::kem_seed(&entropy, net).unwrap().to_vec()),
                ("change", Keys::change_secret(&entropy, net).unwrap().to_vec()),
                ("pk", keys.address().pk.to_vec()),
                ("pk_d", keys.address().pk_d.to_vec()),
                ("ek", pair.address().ek.to_vec()),
            ] {
                assert!(seen.insert(bytes), "{what} of {net:?} is another network's too");
            }
        }
        assert_eq!(seen.len(), 24);
        // MainNet moved too: nothing of it is what the labels without a network gave.
        let seed = bip39_seed(&entropy);
        let mut old_sk = [0u8; 32];
        old_sk[1..].copy_from_slice(&mac(b"AGC/v1/wallet/spend", &seed)[..31]);
        let (sk, _) = Keys::secrets(&entropy, MainNet).unwrap();
        assert_ne!(*sk, old_sk);
        assert_ne!(
            Keys::from_entropy(&entropy, MainNet, &mut h).unwrap().pair_address().to_text(MainNet),
            "fKiH6ubjLaF4weN14kijazUjzTHgpvvY6X7tjX1janXQSFxLK1tiX4iwBsgfiUgYUKVBQPhuJH8evM8kktkDmNqJrsE5w",
            "the address of this entropy before D-902"
        );
    }

    // ---- the wallet file (T2a) ------------------------------------------------------------------------------------------------------------------

    fn agc_wallet(path: &Path, args: &[&str], stdin: &str) -> (bool, String, String) {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let mut c = Command::new(env!("CARGO_BIN_EXE_agc-wallet"))
            .args(["--wallet", path.to_str().unwrap(), "--passphrase-stdin"])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // A command refused before it reads stdin closes it: that is not this helper's failure.
        let _ = c.stdin.take().unwrap().write_all(stdin.as_bytes());
        let o = c.wait_with_output().unwrap();
        (o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
    }

    /// Every command that derives a key or spends, as it would be run on `net` (`send` is given an address of that network).
    fn commands(flag: &[&str], to: &str) -> Vec<Vec<String>> {
        let node = "127.0.0.1:1";
        let c = "07".repeat(32);
        [
            vec!["list"],
            vec!["address"],
            vec!["send", "--to", to, "--amount", "5", "--city", "6", "--node", node],
            vec!["sweep", "--node", node],
            vec!["scan", "--node", node],
            vec!["rescan", "--node", node],
            vec!["status", "--node", node],
            vec!["award-pk", "--c", &c],
        ]
        .into_iter()
        .map(|cmd| cmd.iter().chain(flag).map(|s| s.to_string()).collect())
        .collect()
    }

    /// The file as it was written before it recorded a network: the same state without the field, sealed under the same key and header.
    fn without_network(path: &Path) {
        use chacha20poly1305::{
            aead::{Aead, KeyInit, Payload},
            XChaCha20Poly1305, XNonce,
        };
        const HEADER: usize = 4 + 1 + 12 + 16 + 24;
        let bytes = std::fs::read(path).unwrap();
        let word = |o: usize| u32::from_le_bytes(bytes[o..o + 4].try_into().unwrap());
        let params = argon2::Params::new(word(5), word(9), word(13), Some(32)).unwrap();
        let mut key = [0u8; 32];
        argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params).hash_password_into(b"a passphrase", &bytes[17..33], &mut key).unwrap();
        let cipher = XChaCha20Poly1305::new((&key).into());
        let nonce = XNonce::from_slice(&bytes[33..57]);
        let aad = &bytes[..HEADER];
        let plain = cipher.decrypt(nonce, Payload { msg: &bytes[HEADER..], aad }).unwrap();
        let mut state: serde_json::Value = serde_json::from_slice(&plain).unwrap();
        assert!(state.as_object_mut().unwrap().remove("network").is_some(), "the file recorded its network");
        let sealed = cipher.encrypt(nonce, Payload { msg: &serde_json::to_vec(&state).unwrap(), aad }).unwrap();
        std::fs::write(path, [aad, &sealed[..]].concat()).unwrap();
    }

    #[test]
    fn story_24_7_a_wallet_file_refuses_another_network() {
        let mut h = Hasher::new().unwrap();
        let d = std::env::temp_dir().join(format!("agc-24-7-net-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let path = d.join("w.agcw");
        let entropy: Vec<u8> = (0u8..32).collect();
        let phrase = Keys::phrase(&entropy).unwrap();
        // The binary itself makes the file, on LocalNet.
        let (ok, out, err) = agc_wallet(&path, &["--network", "local", "restore"], &format!("{}\na passphrase\na passphrase\n", &*phrase));
        assert!(ok, "{out}{err}");
        let local = Keys::from_entropy(&entropy, LocalNet, &mut h).unwrap();
        assert!(out.contains(&local.pair_address().to_text(LocalNet)), "{out}");
        let before = std::fs::read(&path).unwrap();

        let to_of = |net: Network| local.pair_address().to_text(net);
        for (flag, asked) in [(vec![], MainNet), (vec!["--network", "main"], MainNet), (vec!["--network", "test"], TestNet)] {
            for cmd in commands(&flag, &to_of(asked)) {
                let args: Vec<&str> = cmd.iter().map(String::as_str).collect();
                let (ok, out, err) = agc_wallet(&path, &args, "a passphrase\n");
                assert!(!ok, "{args:?}: {out}");
                assert!(err.contains("this wallet file is for LocalNet") && err.contains("--network local"), "{args:?}: {err}");
                assert!(!out.contains(&to_of(asked)), "{args:?}: {out}");
                assert_eq!(std::fs::read(&path).unwrap(), before, "{args:?} wrote to the file");
            }
        }
        // Control: with its own network each command gets past the file (the five that need a node then fail for the node's sake).
        for cmd in commands(&["--network", "local"], &to_of(LocalNet)) {
            let args: Vec<&str> = cmd.iter().map(String::as_str).collect();
            let (ok, out, err) = agc_wallet(&path, &args, "a passphrase\n");
            // The two refusals' own words (`address` names the file's network in its success line too).
            let said = format!("{out}{err}");
            assert!(!said.contains("and this command is acting on") && !said.contains("records no network"), "{args:?}: {said}");
            if ["list", "address", "award-pk"].contains(&args[0]) {
                assert!(ok, "{args:?}: {err}");
            }
        }

        // A file from before it recorded a network derives nothing, whatever network is named.
        without_network(&path);
        let before = std::fs::read(&path).unwrap();
        for (flag, asked) in [(vec![], MainNet), (vec!["--network", "local"], LocalNet)] {
            for cmd in commands(&flag, &to_of(asked)) {
                let args: Vec<&str> = cmd.iter().map(String::as_str).collect();
                let (ok, out, err) = agc_wallet(&path, &args, "a passphrase\n");
                assert!(!ok && err.contains("records no network") && err.contains("Restore from your seed"), "{args:?}: {out}{err}");
                assert_eq!(std::fs::read(&path).unwrap(), before, "{args:?} wrote to the file");
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
