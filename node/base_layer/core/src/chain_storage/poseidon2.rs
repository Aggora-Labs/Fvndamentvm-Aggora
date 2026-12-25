// Copyright 2026. The AggoraCoin Project
//
// Story 2.5 (docs/design.md §3.4 H-1, §9): the Poseidon2 hash the note tree is built with, bit-for-bit the same primitive
// `circuits/payment`'s verification key was frozen against.
//
// ⭐ **Story 14.3 (Epic 14, D-233): it now runs IN THIS PROCESS.** It used to go over a pipe to one long-lived `bb msgpack run` child
// (Stories 2.5, 13.1, 13.10, 13.13 each built machinery for that child dying). The permutation and the sponge are the standalone crate
// `poseidon2/` (`agc-poseidon2`), which the wallet calls too: ONE implementation for the node and the wallet (H-1). It was proven byte for
// byte against the old toolchain's hash before Story 14.8 removed that toolchain; the record of that run is `poseidon2/golden/hashing-golden.txt`
// (a dated record) and the PLONK circuit is held to the same answers by `circuits/plonk/payment/hash_test.go`. Since Story 14.8 nothing outside
// this process hashes, proves or verifies for the node (the verifier is `agc_plonk_verifier`, in process). This file must never diverge from
// `circuits/plonk/REGISTRY.md` and the Go circuit's hash (`circuits/plonk/payment/hash.go`): a second implementation of this hash is a second
// chain (Code Map, "Two Poseidon2 implementations is two chains").
//
// Domain separation (H-1): every tagged hash absorbs its role's tag as the FIRST sponge input. `TAG_NODE` is the
// one `notes.rs` uses; `TAG_AWARD_COMMIT` / `TAG_PROGRESS_LINK` are the award chain's (D-60, node-only, not in the
// circuit). The rest of the registry is carried here, each checked against its ASCII spelling by a test, so a
// future story that needs one of them inherits an already-verified constant instead of retyping the hex literal.

/// A BN254 scalar-field element, as the 32 big-endian bytes `bb` and the circuit's public-input words use
/// (mirrors `circuits/payment/harness/src/field.rs::F`).
pub type Field = [u8; 32];

/// `from_be_bytes(x.to_be_bytes())`, zero-extended: the field element of a `u64` (mirrors `field::from_u64`).
pub fn from_u64(x: u64) -> Field {
    let mut f = [0u8; 32];
    f[24..].copy_from_slice(&x.to_be_bytes());
    f
}

/// The field element of a `u128` (mirrors `field::from_u128`): Story 2.6 needs this for `k`, which is a public
/// input up to `2^64` but carried in the wire model as `u128` (matching `phase1_math::KTable::k`'s return type).
pub fn from_u128(x: u128) -> Field {
    let mut f = [0u8; 32];
    f[16..].copy_from_slice(&x.to_be_bytes());
    f
}

/// A big-endian integer of at most 32 bytes (mirrors `field::from_be_bytes`).
pub fn from_be_bytes(b: &[u8]) -> Field {
    assert!(b.len() <= 32, "a field element is at most 32 bytes here");
    let mut f = [0u8; 32];
    f[32 - b.len()..].copy_from_slice(b);
    f
}

/// The domain-tag registry's tag for an ASCII name: the big-endian integer of its bytes
/// (`circuits/payment/src/tags.nr`, README "The domain-tag registry").
pub fn tag(name: &str) -> Field {
    from_be_bytes(name.as_bytes())
}

/// `H(TAG_NODE, left, right)`: an internal node of the note tree (README §3.3). The four after it are the circuit's
/// other roles, carried so a later story does not re-derive them.
pub const TAG_NODE_ASCII: &str = "AGC/v1/node";
pub const TAG_PK_ASCII: &str = "AGC/v1/pk";
pub const TAG_NOTE_ASCII: &str = "AGC/v1/note";
pub const TAG_NULLIFIER_ASCII: &str = "AGC/v1/nullifier";
pub const TAG_CIPHERTEXT_ASCII: &str = "AGC/v1/ciphertext";
/// Story 8.5: the blinding `r` of a Foundation payment's note, `r = H(TAG_FOUNDATION_NOTE, seq)`: so it can never equal a coinbase's
/// `r = height` (H-1). Node-only, not in the circuit (the circuit sees only the note hash).
pub const TAG_FOUNDATION_NOTE_ASCII: &str = "AGC/v1/foundation-note";
/// Story 2.19 (D-127 §1): the blinding `r` of a stage release's note, `r = H(TAG_RELEASE_NOTE, C, bps)`. `(C, bps)` is unique to one
/// release (an award's `C` is registered once and forever, and a checkpoint is released once), and the tag keeps it from ever equalling a
/// coinbase's `r = height` or a Foundation note's `r = H(TAG_FOUNDATION_NOTE, seq)`. Node-only, not in the circuit (the circuit sees
/// only the note hash). `circuits/plonk/REGISTRY.md` §3.2 and §3.6.
pub const TAG_RELEASE_NOTE_ASCII: &str = "AGC/v1/release-note";
/// Story 16.38 (D-824 §1, D-825 §1, DW-1024): the first leaf of each network's note tree,
/// `L(net) = H(TAG_NETWORK_LEAF, net byte, G0_hi, G0_lo)` (`G0` = the pre-leaf genesis id). Node-only, not in the circuit: the
/// circuit proves membership against a root and never sees what a leaf is. `circuits/plonk/REGISTRY.md` §2 and §7.
pub const TAG_NETWORK_LEAF_ASCII: &str = "AGC/v1/network-leaf";
/// D-60 (Story 5.2): the award's checkpoint hash chain, `C = H(TAG_AWARD_COMMIT, code, k1)` and
/// `k(i-1) = H(TAG_PROGRESS_LINK, code, k(i))`. The RULE and the tag strings are `phase1_math`'s (a test pins that
/// these spellings equal its constants); the hash is this module's one handle. Not used by the circuit.
/// ⛔ Imported from `phase1_math`, never restated (D-59: one copy of each tag, NFR4).
pub const TAG_AWARD_COMMIT_ASCII: &str = ascii(phase1_math::TAG_AWARD_COMMIT);
pub const TAG_PROGRESS_LINK_ASCII: &str = ascii(phase1_math::TAG_PROGRESS_LINK);

/// A tag's bytes as the `&str` this registry is written in; a non-UTF-8 tag fails the build.
const fn ascii(tag: &'static [u8]) -> &'static str {
    match std::str::from_utf8(tag) {
        Ok(s) => s,
        Err(_) => panic!("a domain tag is ASCII"),
    }
}

/// Why a hash was refused. **There is exactly one reason.** The `bb` child is gone (Story 14.3), so there is no spawn, no pipe, no wrong
/// binary and no "the hasher died": a hash of canonical inputs cannot fail.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Poseidon2Error {
    /// D-61 §3: input `index` is at or above the BN254 scalar modulus. The pinned `bb` REFUSES such a value (it does not reduce it), so the
    /// sponge refuses it too, BEFORE hashing, with this same variant: a native hasher that silently reduced it would be a consensus change.
    #[error("poseidon2 input {index} is not a canonical BN254 field element (>= the modulus); refused before hashing (D-61)")]
    NonCanonical { index: usize },
}

impl From<agc_poseidon2::Error> for Poseidon2Error {
    fn from(e: agc_poseidon2::Error) -> Self {
        match e {
            agc_poseidon2::Error::NonCanonical { index } => Poseidon2Error::NonCanonical { index },
        }
    }
}

/// **Story 13.1 (F-2, DW-351): a hashing failure while deriving a note, as a type of its own.** Kept by Story 14.3 for what it still
/// guards: a refused non-canonical input (D-61) is a verdict on whoever supplied it, and ⛔ **there is deliberately NO
/// `From<HasherFault> for AgcBlockError`**: a bare `?` from a hasher failure into a block error (the F-2 bug: it listed an honest block and
/// blamed its sender) does not compile, so every call site must choose. The only conversion offered is into `AgcStateError`
/// (`chain_storage/agc_state/mod.rs`), which decides. `chain_storage/agc_state/tests/awards/story_13_1.rs`'s
/// `a_hasher_fault_cannot_become_a_block_error` pins the absence. (The dead-hasher half of this type's reason, the `bb` child dying, left
/// with the child.)
#[derive(Debug, thiserror::Error)]
#[error("the hasher failed: {0}")]
pub struct HasherFault(pub Poseidon2Error);

impl From<Poseidon2Error> for HasherFault {
    fn from(e: Poseidon2Error) -> Self {
        HasherFault(e)
    }
}

/// README §3.4's `node(6, 7)` known answer, kept as a test fixture (the start-up self-check against a possibly wrong `bb` is gone with the
/// `bb` child: the code under test is this crate, and the differential is its gate).
#[cfg(test)]
pub(crate) const NODE_6_7: Field = [
    0x2d, 0xb4, 0xa3, 0x50, 0xd1, 0xff, 0x19, 0xe5, 0x53, 0x01, 0x8f, 0x4c, 0xd5, 0x01, 0x8f, 0xb7, 0x71, 0x75, 0xf7,
    0xd4, 0x35, 0x0b, 0x5c, 0xae, 0xb2, 0x00, 0xc7, 0x3e, 0x41, 0x2e, 0x13, 0xb7,
];

/// The node's one Poseidon2 handle. **A unit, since Story 14.3:** it holds no process, no pipe and no state, so it cannot die, and
/// `&mut self` on its methods is kept only so that no caller changes. Needs no `bb`, no CRS file and no `PATH`.
#[derive(Debug, Default)]
pub struct Poseidon2(());

impl Poseidon2 {
    /// A hasher. Infallible; it returns `Result` only so the (many) callers that `?` or `.expect` it do not change.
    pub fn new() -> Result<Self, Poseidon2Error> {
        Ok(Poseidon2(()))
    }

    /// The sponge itself: width 4, rate 3, capacity 1, exactly as README §3.1 and `src/hash.nr` describe it, computed by
    /// `agc_poseidon2::hash` (the crate the wallet calls too: NFR4's "one copy" principle, applied to the hash).
    ///
    /// ⛔ **D-61 §3: every input is checked for being canonical BEFORE anything is hashed** (the crate does it at its boundary), so a
    /// stranger-supplied value is refused with `NonCanonical { index }` and never reduced. It adds no consensus rejection of its own (a value
    /// that cannot be hashed cannot match a commitment or a link).
    pub fn sponge(&mut self, inputs: &[Field]) -> Result<Field, Poseidon2Error> {
        Ok(agc_poseidon2::hash(inputs)?)
    }

    /// `node = H(TAG_NODE, left, right)` — the note tree's internal-node hash (README §3.3, `src/hash.nr::hash_node`).
    pub fn node(&mut self, left: &Field, right: &Field) -> Result<Field, Poseidon2Error> {
        self.sponge(&[tag(TAG_NODE_ASCII), *left, *right])
    }

    /// ⭐ **Story 24.7a (D-900 item 2): `nullifier = H(TAG_NULLIFIER, sk, commitment, r)`**, with `r` the note's own blinding (`circuits/plonk/REGISTRY.md` section 2). The
    /// ONE place the node computes a nullifier: the old two-input form `H(TAG_NULLIFIER, sk, commitment)` is computed nowhere. A payment's nullifier is
    /// carried, not derived, so the node itself never calls this on a payment path; tests and tools that build a spend do, and the known answer
    /// `nullifier(8, 9, 10) = 0x0add4e50...6aec` pins it against the circuit (`story_24_7a_the_nullifier_is_the_four_input_form`).
    pub fn nullifier(&mut self, sk: &Field, commitment: &Field, r: &Field) -> Result<Field, Poseidon2Error> {
        self.sponge(&[tag(TAG_NULLIFIER_ASCII), *sk, *commitment, *r])
    }

    /// `C = H(TAG_AWARD_COMMIT, code, K1_hi, K1_lo, expiry_epoch, city)` (Story 17.12 added `city`; D-60, D-132, D-134, D-135): an award's identity. The rule
    /// is `phase1_math::award_commitment`'s; this supplies the Poseidon2 sponge. `code` is a field element: a value at or
    /// above the BN254 modulus is refused by `sponge` with `NonCanonical` (D-61). `k1_public` is any
    /// 32-byte compressed Ed25519 key: it enters as two 128-bit halves, so it always hashes.
    pub fn award_commitment(&mut self, code: &Field, k1_public: &[u8; 32], expiry_epoch: u32, city: u32) -> Result<Field, Poseidon2Error> {
        phase1_math::award_commitment(|i| self.sponge(i), code, k1_public, expiry_epoch, city)
    }

    /// **Story 16.38: a network's first note-tree leaf**, `L = H(TAG_NETWORK_LEAF, from_u64(net_byte), G0_hi, G0_lo)`, with `G0` split into two
    /// 128-bit halves (never reduced mod r: `phase1_math::split_k1`, the `K1_hi, K1_lo` precedent). Every input is canonical, so it always hashes.
    pub fn network_leaf(&mut self, net_byte: u8, g0: &[u8; 32]) -> Result<Field, Poseidon2Error> {
        let (hi, lo) = phase1_math::split_k1(g0);
        self.sponge(&[tag(TAG_NETWORK_LEAF_ASCII), from_u64(u64::from(net_byte)), hi, lo])
    }

    /// `k(i-1) = H(TAG_PROGRESS_LINK, code, ctx, G_hi, G_lo, k(i))` (D-60; Story 17.12 added `ctx = expiry << 32 | city` and the chain's genesis `G`): one link of the chain, Story 5.3's check. ⚠️ As for
    /// `award_commitment`, `code` and `k_i` are field elements: a value at or above the BN254 modulus is refused by `sponge`
    /// with `NonCanonical` (D-61).
    pub fn progress_link(
        &mut self,
        code: &Field,
        expiry_epoch: u32,
        city: u32,
        genesis: &[u8; 32],
        k_i: &Field,
    ) -> Result<Field, Poseidon2Error> {
        phase1_math::progress_link(|i| self.sponge(i), code, expiry_epoch, city, genesis, k_i)
    }
}

/// Story 26.2 (D-919, D-925): the rules of this file that the genesis manifest carries, each read from the constant itself.
pub(crate) fn genesis_values() -> Vec<(&'static str, String)> {
    vec![
        ("TAG_NODE_ASCII", hex::encode(TAG_NODE_ASCII.as_bytes())),
        ("TAG_NOTE_ASCII", hex::encode(TAG_NOTE_ASCII.as_bytes())),
        ("TAG_FOUNDATION_NOTE_ASCII", hex::encode(TAG_FOUNDATION_NOTE_ASCII.as_bytes())),
        ("TAG_RELEASE_NOTE_ASCII", hex::encode(TAG_RELEASE_NOTE_ASCII.as_bytes())),
        ("TAG_NETWORK_LEAF_ASCII", hex::encode(TAG_NETWORK_LEAF_ASCII.as_bytes())),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(f: &Field) -> String {
        let mut s = String::from("0x");
        for b in f {
            s.push_str(&format!("{b:02x}"));
        }
        s
    }

    #[test]
    fn from_u128_zero_extends_to_a_32_byte_big_endian_field() {
        assert_eq!(from_u128(0), [0u8; 32]);
        let mut want = [0u8; 32];
        want[31] = 1;
        assert_eq!(from_u128(1), want);
        // 2^64 exactly: the value `k(0)` (SCALE) takes, which does not fit a u64. `(1u128 << 64).to_be_bytes()`
        // is 16 bytes with a single 1 at index 7 (bit 64 is the low bit of the high 8-byte half); zero-extended
        // into the 32-byte field at offset 16, that lands at index 16 + 7 = 23.
        let mut want = [0u8; 32];
        want[23] = 1;
        assert_eq!(from_u128(1u128 << 64), want);
    }

    #[test]
    fn tags_are_their_ascii_spelling_big_endian() {
        // `circuits/payment/src/tags.nr`'s "Tag (field, hex)" column, zero-extended to 32 bytes.
        assert_eq!(
            hex(&tag(TAG_PK_ASCII)),
            "0x00000000000000000000000000000000000000000000004147432f76312f706b"
        );
        assert_eq!(
            hex(&tag(TAG_NOTE_ASCII)),
            "0x0000000000000000000000000000000000000000004147432f76312f6e6f7465"
        );
        assert_eq!(
            hex(&tag(TAG_NODE_ASCII)),
            "0x0000000000000000000000000000000000000000004147432f76312f6e6f6465"
        );
        assert_eq!(
            hex(&tag(TAG_NULLIFIER_ASCII)),
            "0x000000000000000000000000000000004147432f76312f6e756c6c6966696572"
        );
        assert_eq!(
            hex(&tag(TAG_CIPHERTEXT_ASCII)),
            "0x0000000000000000000000000000004147432f76312f63697068657274657874"
        );
    }

    #[test]
    fn the_five_tags_are_distinct() {
        let tags = [
            TAG_PK_ASCII,
            TAG_NOTE_ASCII,
            TAG_NODE_ASCII,
            TAG_NULLIFIER_ASCII,
            TAG_CIPHERTEXT_ASCII,
        ];
        for (i, a) in tags.iter().enumerate() {
            for b in &tags[i + 1..] {
                assert_ne!(tag(a), tag(b), "{a} and {b} must not share a tag (H-1)");
            }
        }
    }

    /// README §3.4's `node(6, 7)` known answer, computed by the pinned `bb` through this exact function.
    /// A mismatch here means this node's Poseidon2 is not the circuit's, i.e. a fork (Code Map).
    #[test]
    fn node_hash_matches_the_circuits_known_answer() {
        let mut p = Poseidon2::new().expect("hasher");
        let got = p.node(&from_u64(6), &from_u64(7)).expect("hash");
        assert_eq!(
            hex(&got),
            "0x2db4a350d1ff19e553018f4cd5018fb77175f7d4350b5caeb200c73e412e13b7"
        );
        assert_eq!(got, NODE_6_7, "the start-up self-check must carry the same known answer");
    }

    /// Story 8.5: the Foundation note's tag is pinned to its spelling.
    #[test]
    fn the_foundation_note_tag_is_its_ascii_spelling_big_endian() {
        assert_eq!(TAG_FOUNDATION_NOTE_ASCII, "AGC/v1/foundation-note");
        let t = tag(TAG_FOUNDATION_NOTE_ASCII);
        assert_eq!(&t[32 - 22..], TAG_FOUNDATION_NOTE_ASCII.as_bytes());
        assert!(t[..10].iter().all(|b| *b == 0));
    }

    #[test]
    fn the_award_tags_are_the_models_and_distinct_from_the_others() {
        assert_eq!(TAG_AWARD_COMMIT_ASCII.as_bytes(), phase1_math::TAG_AWARD_COMMIT);
        assert_eq!(TAG_PROGRESS_LINK_ASCII.as_bytes(), phase1_math::TAG_PROGRESS_LINK);
        assert_eq!(tag(TAG_AWARD_COMMIT_ASCII), phase1_math::tag_field(phase1_math::TAG_AWARD_COMMIT));
        assert_eq!(tag(TAG_PROGRESS_LINK_ASCII), phase1_math::tag_field(phase1_math::TAG_PROGRESS_LINK));
        let all = [
            TAG_PK_ASCII,
            TAG_NOTE_ASCII,
            TAG_NODE_ASCII,
            TAG_NULLIFIER_ASCII,
            TAG_CIPHERTEXT_ASCII,
            TAG_AWARD_COMMIT_ASCII,
            TAG_PROGRESS_LINK_ASCII,
            TAG_FOUNDATION_NOTE_ASCII,
            TAG_RELEASE_NOTE_ASCII,
            TAG_NETWORK_LEAF_ASCII,
        ];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(tag(a), tag(b), "{a} and {b} must not share a tag (H-1)");
            }
        }
    }

    /// D-60: known answers of the award chain's two roles, through the node's one Poseidon2 handle (frozen at genesis).
    #[test]
    fn the_award_derivations_match_poseidon2_known_answers() {
        let mut p = Poseidon2::new().expect("hasher");
        let (code, k) = ([7u8; 32], [9u8; 32]);
        let g = [0x11u8; 32];
        let c = p.award_commitment(&code, &k, 18, 5).expect("hash");
        let l = p.progress_link(&code, 18, 5, &g, &k).expect("hash");
        // Story 17.12: the commitment is the raw sponge over [tag, code, K1_hi, K1_lo, expiry, city]; the link over [tag, code, ctx, G_hi, G_lo, k].
        let (hi, lo) = phase1_math::split_k1(&k);
        let (g_hi, g_lo) = phase1_math::split_k1(&g);
        assert_ne!(c, l);
        assert_eq!(c, p.sponge(&[tag(TAG_AWARD_COMMIT_ASCII), code, hi, lo, from_u64(18), from_u64(5)]).unwrap());
        assert_eq!(l, p.sponge(&[tag(TAG_PROGRESS_LINK_ASCII), code, from_u64((18u64 << 32) | 5), g_hi, g_lo, k]).unwrap());
        assert_eq!(hex(&c), "0x28e2ead19cdaca358573de455e385f20e01994f01b9af372996876d7c7f5f0eb");
        assert_eq!(hex(&l), "0x0891386562a126106162df12e0b206cf2b78ad008ea7f7323046c888c85b2651");
        // code and the expiry are absorbed by the commitment; code by the link.
        assert_ne!(c, p.award_commitment(&[1u8; 32], &k, 18, 5).unwrap());
        assert_ne!(c, p.award_commitment(&code, &k, 19, 5).unwrap());
        assert_ne!(c, p.award_commitment(&code, &k, 18, 6).unwrap(), "the city is absorbed (DR-5)");
        // A key whose first byte is >= 0x30 (not a field element as one value) hashes: it enters as two 128-bit halves.
        assert!(p.award_commitment(&code, &[0xFF; 32], 18, 5).is_ok());
        assert_ne!(l, p.progress_link(&[1u8; 32], 18, 5, &g, &k).unwrap());
        assert_ne!(l, p.progress_link(&code, 19, 5, &g, &k).unwrap(), "the expiry is absorbed (DR-1)");
        assert_ne!(l, p.progress_link(&code, 18, 6, &g, &k).unwrap(), "the city is absorbed");
        assert_ne!(l, p.progress_link(&code, 18, 5, &[0x22; 32], &k).unwrap(), "the chain's genesis is absorbed (a link made for one network releases on no other)");
    }

    /// D-61 §3: a non-canonical input is refused BEFORE hashing, at every position, with the same variant it always had, and the handle
    /// is still fine afterwards (the failure that was measured with `bb` was that one refused value broke the pipe for every later hash).
    #[test]
    fn a_non_canonical_input_is_refused_at_every_position_and_does_not_poison_the_handle() {
        use crate::validation::payment::BN254_FR_MODULUS_BE;
        let mut p = Poseidon2::new().expect("hasher");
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
                    match p.sponge(&inputs) {
                        Err(Poseidon2Error::NonCanonical { index }) => assert_eq!(index, pos, "width {width}"),
                        other => panic!("width {width} pos {pos}: expected NonCanonical, got {other:?}"),
                    }
                    // The handle is healthy after every refusal.
                    assert_eq!(p.node(&from_u64(6), &from_u64(7)).expect("the handle must survive a refusal"), NODE_6_7);
                }
            }
        }
        // The largest canonical value is accepted, in every position.
        for pos in 0..3 {
            let mut inputs = [from_u64(1), from_u64(2), from_u64(3)];
            inputs[pos] = p_minus_1;
            p.sponge(&inputs).expect("r - 1 is a field element");
        }
        // The tags and the two award roles go through the same guard.
        // `code` is position 1 of the commitment now (K1 is two halves and can never be non-canonical, D-135).
        assert!(matches!(p.award_commitment(&[0xC0; 32], &[1u8; 32], 18, 5), Err(Poseidon2Error::NonCanonical { index: 1 })));
        assert!(matches!(p.progress_link(&from_u64(1), 18, 5, &[0x11; 32], &[0xC0; 32]), Err(Poseidon2Error::NonCanonical { index: 5 })));
    }

    /// Serialises the tests that change the process environment, and restores `PATH` and `HOME` on drop: even on a panic, and
    /// to UNSET when they were originally unset. Same shape as the wallet's `EnvGuard` in `wallet/src/hash.rs`.
    struct EnvGuard {
        saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    impl EnvGuard {
        const VARS: [&'static str; 2] = ["PATH", "HOME"];

        fn new() -> Self {
            static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let _lock = ENV.lock().unwrap_or_else(|e| e.into_inner());
            EnvGuard { saved: Self::VARS.iter().map(|k| (*k, std::env::var_os(k))).collect(), _lock }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            for (k, v) in &self.saved {
                // SAFETY: serialised by the mutex above, and this crate's tests run with --test-threads=1.
                unsafe {
                    match v {
                        Some(v) => std::env::set_var(k, v),
                        None => std::env::remove_var(k),
                    }
                }
            }
        }
    }

    /// **Story 14.3: hashing needs no `bb`.** With `PATH` empty and no `HOME`, the hasher starts and gives README section 3.4's known answers (Story 14.8: the
    /// node has no CRS handling left at all).
    #[test]
    fn hashing_needs_no_bb_no_path_and_no_home() {
        let _env = EnvGuard::new();
        // SAFETY: as in `EnvGuard::drop`.
        unsafe {
            std::env::set_var("PATH", "");
            std::env::remove_var("HOME");
        }
        let mut p = Poseidon2::new().expect("hasher");
        assert_eq!(p.node(&from_u64(6), &from_u64(7)).unwrap(), NODE_6_7);
        assert_eq!(hex(&p.sponge(&[tag(TAG_PK_ASCII), from_u64(1)]).unwrap()), "0x203af5eb93c957e7cf1129b92ab72675ae26a8ea46e9918dfd5ddf943c42ac5c");
        let mut z = [0u8; 32];
        for _ in 0..40 {
            z = p.node(&z, &z).unwrap();
        }
        assert_eq!(hex(&z), "0x1076d36ba8a290516df3cf0a61632241b6dfb9bd5d236190f113791104f5cfba");
    }

    // ---- Story 14.3: the golden record, produced and green on the unmodified tree BEFORE the hasher stopped using bb -------------------------------------------

    pub(crate) fn unhex(s: &str) -> Field {
        let s = s.trim().trim_start_matches("0x");
        let mut f = [0u8; 32];
        for i in 0..32 {
            f[i] = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap();
        }
        f
    }

    /// `poseidon2/golden/hashing-golden.txt`, written by the (since removed) harness's `golden` bin from the PINNED `bb` (a dated record; Story 14.8 moved it here from `circuits/payment/golden/`). Produced, and this test green,
    /// on the unmodified tree before the swap; committed with this story (Story 14.3).
    pub(crate) fn golden() -> std::collections::BTreeMap<String, Field> {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../poseidon2/golden/hashing-golden.txt"))
            .expect("the golden hashing record");
        text.lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .map(|l| {
                let (k, v) = l.split_once(" = ").expect("key = value");
                (k.to_string(), unhex(v))
            })
            .collect()
    }

    /// **Story 14.3, golden roots:** 64 notes appended to the REAL note tree (depth 40, one block each) with this hasher: every pk,
    /// commitment, nullifier, root after each append, the two empty roots, and every note's path root as of its own append, equal the record
    /// the pinned `bb` wrote. Green before the swap and green after it.
    #[test]
    fn the_golden_hashing_record_is_reproduced_byte_for_byte() {
        use crate::chain_storage::notes::{root_through, NoteTree, NoteTreeStorage};
        let g = golden();
        assert_eq!(g.len(), 2 + 64 * 5);
        let mut p = Poseidon2::new().expect("hasher");
        let mut tree = NoteTree::new(NoteTreeStorage::in_memory(), 40, &mut p).expect("tree");
        assert_eq!(tree.zero_hash(1), g["empty1"]);
        assert_eq!(tree.zero_hash(40), g["empty40"]);
        assert_eq!(tree.root().unwrap(), g["empty40"]);
        for i in 0..64u64 {
            let sk = from_u64(i + 1000);
            let pk = p.sponge(&[tag(TAG_PK_ASCII), sk]).unwrap();
            let c = p.sponge(&[tag(TAG_NOTE_ASCII), pk, from_u64(100 + i), from_u64(7 * i + 3), from_u64(i % 7)]).unwrap();
            // Story 24.7a P6 (D-900 item 2): the nullifier takes the note's own `r`; the record's nullifier lines are regenerated by `poseidon2/examples/golden_nullifiers.rs`.
            let nf = p.sponge(&[tag(TAG_NULLIFIER_ASCII), sk, c, from_u64(7 * i + 3)]).unwrap();
            assert_eq!(pk, g[&format!("pk.{i}")], "pk.{i}");
            assert_eq!(c, g[&format!("note.{i}")], "note.{i}");
            assert_eq!(nf, g[&format!("nullifier.{i}")], "nullifier.{i}");
            tree.begin_block(i + 1).unwrap();
            assert_eq!(tree.append_output(&mut p, c, [0u8; 32]).unwrap(), i);
            assert_eq!(tree.commit_block().unwrap(), g[&format!("root.{i}")], "root.{i}");
            // The note's own membership path as of its append reaches that root (a different value for every note).
            let path = tree.path(i).unwrap();
            assert_eq!(root_through(&mut p, c, i, &path).unwrap(), g[&format!("path_root.{i}")], "path_root.{i}");
        }
    }

    /// **Story 14.3: before/after hashing time** (evidence, not a gate): `cargo test --release -p tari_core --lib
    /// poseidon2::tests::timing -- --ignored --nocapture`. A tree append of 10,000 notes at depth 40 is 400,000 hashes.
    #[test]
    #[ignore]
    fn timing_a_tree_append_of_10000_notes() {
        use crate::chain_storage::notes::{NoteTree, NoteTreeStorage};
        let mut p = Poseidon2::new().expect("hasher");
        let mut tree = NoteTree::new(NoteTreeStorage::in_memory(), 40, &mut p).expect("tree");
        let start = std::time::Instant::now();
        let mut height = 1;
        for block in 0..100u64 {
            tree.begin_block(height).unwrap();
            for j in 0..100u64 {
                tree.append_output(&mut p, from_u64(block * 100 + j + 1), [0u8; 32]).unwrap();
            }
            tree.commit_block().unwrap();
            height += 1;
        }
        println!("TIMING node: 10,000 appends at depth 40 (400,000 hashes): {:?}", start.elapsed());
    }

    /// Story 24.7a (D-900 item 2): the nullifier is the four-input form, and its known answer is the Go circuit's (`circuits/plonk/payment/hash_test.go`,
    /// `circuits/plonk/REGISTRY.md` section 9): `nullifier(8, 9, 10) = 0x0add4e50...6aec`. The old three-input form of (8, 9) gives another number.
    #[test]
    fn story_24_7a_the_nullifier_is_the_four_input_form() {
        let mut h = Poseidon2::new().unwrap();
        let got = h.nullifier(&from_u64(8), &from_u64(9), &from_u64(10)).unwrap();
        assert_eq!(hex(&got), "0x0add4e501f577f660ad4dd582597709fdb66b5e0b84db258b5796034fe336aec");
        let old = h.sponge(&[tag(TAG_NULLIFIER_ASCII), from_u64(8), from_u64(9)]).unwrap();
        assert_ne!(got, old, "the three-input form is not the nullifier");
        assert_ne!(got, h.nullifier(&from_u64(8), &from_u64(9), &from_u64(11)).unwrap(), "r is bound");
    }
}
