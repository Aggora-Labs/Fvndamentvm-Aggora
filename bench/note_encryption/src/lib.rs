//! AGC's note encryption, exactly as D-17 states it, built so it can be measured (Story 1.6).
//!
//! * **Construction:** Zcash's in-band secret distribution, through the `zcash_note_encryption` crate
//!   (a [`Domain`] for AGC). ChaCha20-Poly1305 under a BLAKE2b KDF, the shared secret from an ECDH.
//! * **Key exchange:** on **Grumpkin** (`ark-grumpkin`, Barretenberg's parameters).
//! * **No memo.** The plaintext is `value (8) || rseed (32)` = 40 bytes; the ciphertext 56 with Poly1305's tag.
//! * **Detection:** a **1-byte view tag** in byte 0 of a **32-byte reserved tag field** (D-17).
//! * **The circuit binds a hash of the ciphertext; it does not prove the encryption** (D-17), so nothing in
//!   this file is ever proved. The binding is Story 2.4's (`circuits/payment/`, a Poseidon2 digest per output over
//!   `epk || ciphertext`, `CT_LEN` = 88, then the tag field); `bind/payment.sh` measures it at this crate's sizes.
//!
//! ⚠️ `[CANDIDATE]` **Everything D-17 does not spell out is a stand-in chosen here, to be measured, not decided:**
//! the plaintext layout, the KDF and view-tag hashes (BLAKE2b, personalised), how `esk` and the commitment
//! randomness come from `rseed` (ZIP 212's shape), and the note commitment itself, which is a BLAKE2b stand-in for
//! the circuit's Poseidon2 `h4(pk, v, r, epoch)`. **None of this has been reviewed by Heiko.**
//! ⚠️ Grumpkin's scalar multiplication here is `ark-ec`'s, **variable-time**: this is a measurement, not a wallet.

use ark_ec::{AffineRepr, CurveGroup, PrimeGroup};
use ark_ff::{BigInteger, PrimeField, Zero};
use ark_grumpkin::{Affine, Fq, Fr as Scalar, Projective};
use ark_serialize::{CanonicalDeserialize, CanonicalSerialize, Compress, Validate};
use blake2b_simd::Params;
use chacha20poly1305::{
    aead::{AeadInPlace, KeyInit},
    ChaCha20Poly1305,
};
use subtle::{Choice, ConstantTimeEq};
use zcash_note_encryption::{
    note_bytes::NoteBytesData, try_note_decryption, Domain, EphemeralKeyBytes, OutPlaintextBytes,
    OutgoingCipherKey, ShieldedOutput,
};

// ---------------------------------------------------------------------------------------------------
// Sizes. These are the bytes the wire carries; tests/sizes.rs asserts every one of them.
// ---------------------------------------------------------------------------------------------------

/// `value` as a u64, little-endian.
pub const VALUE_LEN: usize = 8;
/// The seed the commitment randomness and `esk` are both derived from (ZIP 212's `rseed`).
pub const RSEED_LEN: usize = 32;
/// The note plaintext: everything the recipient's wallet needs to rebuild the commitment and spend.
pub const PLAINTEXT_LEN: usize = VALUE_LEN + RSEED_LEN;
/// Poly1305's tag.
pub const AEAD_TAG_LEN: usize = 16;
/// The note ciphertext on the wire.
pub const CIPHERTEXT_LEN: usize = PLAINTEXT_LEN + AEAD_TAG_LEN;
/// A compressed Grumpkin point: x with the y-sign in a spare bit (`ark-serialize`'s SW flags).
pub const EPK_LEN: usize = 32;
/// D-17: 32 bytes reserved, byte 0 the view tag.
pub const TAG_FIELD_LEN: usize = 32;
/// A note commitment is one BN254 field element (the circuit's `h4(...)`).
pub const COMMITMENT_LEN: usize = 32;
/// What one output adds to a transaction beyond its commitment: what the note encryption costs on the wire.
pub const ENCRYPTION_LEN: usize = EPK_LEN + TAG_FIELD_LEN + CIPHERTEXT_LEN;
/// One whole output record.
pub const OUTPUT_LEN: usize = COMMITMENT_LEN + ENCRYPTION_LEN;
/// What Story 2.4's `circuits/payment` calls a ciphertext (its `CT_LEN`, `[OPEN — Story 1.6]` there): `epk || ciphertext`,
/// 88 B. Its `hash_ciphertext(ct, tag)` binds these bytes followed by the tag field. `bind/payment.sh` reads this value.
pub const PAYMENT_CT_LEN: usize = EPK_LEN + CIPHERTEXT_LEN;

// ---------------------------------------------------------------------------------------------------
// Hashes. Every role gets its own personalisation (H-1).
// ---------------------------------------------------------------------------------------------------

fn blake2b(personal: &[u8], parts: &[&[u8]], out_len: usize) -> Vec<u8> {
    let mut st = Params::new().hash_length(out_len).personal(personal).to_state();
    for p in parts {
        st.update(p);
    }
    st.finalize().as_bytes().to_vec()
}

fn to_scalar(personal: &[u8], parts: &[&[u8]]) -> Scalar {
    // 64 bytes reduced mod the group order: the bias is 2^-256.
    Scalar::from_le_bytes_mod_order(&blake2b(personal, parts, 64))
}

/// A 32-byte value below 2^253, standing in for a BN254 field element.
fn to_field_bytes(personal: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut b: [u8; 32] = blake2b(personal, parts, 32).try_into().unwrap();
    b[31] &= 0x1f;
    b
}

/// The note commitment's randomness, from `rseed`.
fn note_r(rseed: &[u8; 32]) -> [u8; 32] {
    to_field_bytes(b"AGC_note_r", &[rseed])
}

/// `[CANDIDATE]` The view tag: one byte of a hash of the ECDH shared secret (Monero's construction).
pub fn view_tag(secret: &[u8; 32]) -> u8 {
    blake2b(b"AGC_view_tag", &[secret], 32)[0]
}

// ---------------------------------------------------------------------------------------------------
// Keys, notes and outputs
// ---------------------------------------------------------------------------------------------------

/// A Grumpkin point that is **on the curve and not the identity**, and the only kind of key this crate agrees with.
///
/// Why a type: an ECDH whose input is the identity (or whose scalar is zero) yields the identity, whose x-coordinate is
/// no secret at all. Grumpkin has cofactor 1, so every non-identity point has prime order and a non-zero scalar times
/// one can never be the identity: [`Point`] and [`Ivk`]/[`Esk`] (non-zero) together make [`shared_secret_x`]'s `None`
/// unreachable from the [`Domain`], instead of hiding it behind `unwrap_or_default()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point(Affine);

impl Point {
    /// `None` for the identity and for a point that is not on the curve.
    pub fn new(p: Affine) -> Option<Self> {
        (!p.is_zero() && p.is_on_curve()).then_some(Point(p))
    }
    pub fn get(&self) -> &Affine {
        &self.0
    }
}

/// What a recipient's wallet scans with. `pk` is the commitment key (the circuit's `h1(sk)`; a stand-in here),
/// `ivk` the key-exchange secret (never zero), `pk_d = ivk·G` the key a sender encrypts to.
#[derive(Clone)]
pub struct Ivk {
    scalar: Scalar,
    pk: [u8; 32],
    pk_d: Point,
}

impl Ivk {
    /// `None` when `scalar` is zero: `pk_d` would be the identity and every shared secret a fixed one.
    pub fn new(scalar: Scalar, pk: [u8; 32]) -> Option<Self> {
        if scalar.is_zero() {
            return None;
        }
        let pk_d = Point::new((Projective::generator() * scalar).into_affine())?;
        Some(Ivk { scalar, pk, pk_d })
    }

    /// `None` only if the hash of `sk` reduces to zero: probability 2^-254.
    pub fn from_sk(sk: &[u8; 32]) -> Option<Self> {
        Self::new(to_scalar(b"AGC_ivk", &[sk]), to_field_bytes(b"AGC_pk", &[sk]))
    }

    pub fn scalar(&self) -> Scalar {
        self.scalar
    }

    /// What a sender needs to pay this wallet. `[OPEN]` Story 3.2 fixes the address; note it carries a
    /// Grumpkin point beside the commitment key.
    pub fn address(&self) -> Address {
        Address { pk: self.pk, pk_d: self.pk_d }
    }
}

/// Where to send a note. `pk_d` is a [`Point`], so an address whose key is the identity cannot be built, and
/// [`encrypt`] can never be asked to encrypt to one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub pk: [u8; 32],
    pub pk_d: Point,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub to: Address,
    pub value: u64,
    pub rseed: [u8; 32],
    /// The epoch the note is stamped with; public, so the plaintext does not carry it.
    pub epoch: u32,
}

impl Note {
    /// `[CANDIDATE]` A BLAKE2b stand-in for `h4(pk, v, r, epoch)`. The real one is Poseidon2 in Noir.
    pub fn commitment(&self) -> Commitment {
        Commitment(to_field_bytes(
            b"AGC_note_cm",
            &[&self.to.pk, &self.value.to_le_bytes(), &note_r(&self.rseed), &self.epoch.to_le_bytes()],
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Commitment(pub [u8; 32]);

impl From<&Commitment> for Commitment {
    fn from(c: &Commitment) -> Self {
        *c
    }
}

/// The ephemeral secret. Never zero (see [`Point`]).
pub struct Esk(Scalar);

impl Esk {
    pub fn new(s: Scalar) -> Option<Self> {
        (!s.is_zero()).then_some(Esk(s))
    }
    pub fn scalar(&self) -> Scalar {
        self.0
    }
}

impl ConstantTimeEq for Esk {
    fn ct_eq(&self, other: &Self) -> Choice {
        self.0.into_bigint().to_bytes_le().ct_eq(&other.0.into_bigint().to_bytes_le())
    }
}

fn point_to_bytes(p: &Affine) -> [u8; EPK_LEN] {
    let mut b = [0u8; EPK_LEN];
    p.serialize_compressed(&mut b[..]).expect("a Grumpkin point compresses to 32 bytes");
    b
}

/// A recipient's context for reading notes: the epoch a block's notes are stamped with.
pub struct AgcDomain {
    pub epoch: u32,
}

impl Domain for AgcDomain {
    type EphemeralSecretKey = Esk;
    type EphemeralPublicKey = Point;
    type PreparedEphemeralPublicKey = Point;
    type SharedSecret = [u8; 32];
    type SymmetricKey = [u8; 32];
    type Note = Note;
    type Recipient = Address;
    type DiversifiedTransmissionKey = Point;
    type IncomingViewingKey = Ivk;
    type OutgoingViewingKey = ();
    type ValueCommitment = ();
    type ExtractedCommitment = Commitment;
    type ExtractedCommitmentBytes = Commitment;
    type Memo = ();
    type NotePlaintextBytes = NoteBytesData<PLAINTEXT_LEN>;
    type NoteCiphertextBytes = NoteBytesData<CIPHERTEXT_LEN>;
    type CompactNotePlaintextBytes = NoteBytesData<PLAINTEXT_LEN>;
    type CompactNoteCiphertextBytes = NoteBytesData<PLAINTEXT_LEN>;

    /// Never `None`: the crate reads `None` as "a note from before ZIP 212" and then skips the check that the
    /// note reproduces its own `epk`. A hash that reduces to zero (2^-254; finding one is a preimage search) is
    /// mapped to 1 rather than to `None`, so that check can never be skipped.
    fn derive_esk(note: &Note) -> Option<Esk> {
        let s = to_scalar(b"AGC_note_esk", &[&note.rseed]);
        Esk::new(if s.is_zero() { Scalar::from(1u64) } else { s })
    }

    fn get_pk_d(note: &Note) -> Point {
        note.to.pk_d
    }

    fn prepare_epk(epk: Point) -> Point {
        epk
    }

    fn ka_derive_public(_note: &Note, esk: &Esk) -> Point {
        Point::new((Projective::generator() * esk.scalar()).into_affine())
            .expect("a non-zero scalar times the generator of a prime-order group is not the identity")
    }

    fn ka_agree_enc(esk: &Esk, pk_d: &Point) -> [u8; 32] {
        shared_secret_x(&(*pk_d.get() * esk.scalar()).into_affine())
            .expect("a non-identity point times a non-zero scalar in a prime-order group is not the identity")
    }

    /// The step that dominates a scan: one variable-base scalar multiplication per output.
    fn ka_agree_dec(ivk: &Ivk, epk: &Point) -> [u8; 32] {
        shared_secret_x(&(*epk.get() * ivk.scalar()).into_affine())
            .expect("a non-identity point times a non-zero scalar in a prime-order group is not the identity")
    }

    fn kdf(secret: [u8; 32], ephemeral_key: &EphemeralKeyBytes) -> [u8; 32] {
        blake2b(b"AGC_note_kdf", &[&secret, &ephemeral_key.0], 32).try_into().unwrap()
    }

    fn note_plaintext_bytes(note: &Note, _memo: &()) -> Self::NotePlaintextBytes {
        let mut p = [0u8; PLAINTEXT_LEN];
        p[..VALUE_LEN].copy_from_slice(&note.value.to_le_bytes());
        p[VALUE_LEN..].copy_from_slice(&note.rseed);
        NoteBytesData(p)
    }

    // AGC carries no outgoing ciphertext (D-17: the note ciphertext and nothing else), so a sender cannot
    // recover a note it sent from the chain. These four exist only because the trait asks for them.
    fn derive_ock(_: &(), _: &(), _: &Commitment, _: &EphemeralKeyBytes) -> OutgoingCipherKey {
        OutgoingCipherKey([0; 32])
    }
    fn outgoing_plaintext_bytes(_: &Note, _: &Esk) -> OutPlaintextBytes {
        OutPlaintextBytes([0; zcash_note_encryption::OUT_PLAINTEXT_SIZE])
    }
    fn extract_pk_d(_: &OutPlaintextBytes) -> Option<Point> {
        None
    }
    fn extract_esk(_: &OutPlaintextBytes) -> Option<Esk> {
        None
    }

    fn epk_bytes(epk: &Point) -> EphemeralKeyBytes {
        EphemeralKeyBytes(point_to_bytes(epk.get()))
    }

    /// Decompress: one square root in Grumpkin's base field. Refuses the identity, a non-canonical x, an x that
    /// is on no curve point. (Cofactor 1, so every point on the curve is in the group: no subgroup check.)
    fn epk(ephemeral_key: &EphemeralKeyBytes) -> Option<Point> {
        let p = Affine::deserialize_with_mode(&ephemeral_key.0[..], Compress::Yes, Validate::No).ok()?;
        let p = Point::new(p)?;
        // Reject a second encoding of the same point (a spare flag pattern): re-encode and compare. A GUARD, not a check any
        // test exercises: with `ark-serialize` 0.5.0 every non-canonical input the tests use (both flag bits set, x >= p, an x
        // with no square root, the identity) is refused above, by the deserialiser or by `Point::new`, and never reaches this
        // line. It stays so that a later `ark-serialize` that accepted a second encoding could not make one point two `epk`s.
        (point_to_bytes(p.get()) == ephemeral_key.0).then_some(p)
    }

    fn cmstar(note: &Note) -> Commitment {
        note.commitment()
    }

    fn parse_note_plaintext_without_memo_ivk(
        &self,
        ivk: &Ivk,
        plaintext: &Self::CompactNotePlaintextBytes,
    ) -> Option<(Note, Address)> {
        let b = &plaintext.0;
        let value = u64::from_le_bytes(b[..VALUE_LEN].try_into().ok()?);
        let rseed: [u8; 32] = b[VALUE_LEN..].try_into().ok()?;
        let to = ivk.address();
        Some((Note { to: to.clone(), value, rseed, epoch: self.epoch }, to))
    }

    fn parse_note_plaintext_without_memo_ovk(&self, _: &Point, _: &Self::CompactNotePlaintextBytes) -> Option<(Note, Address)> {
        None
    }

    fn split_plaintext_at_memo(&self, plaintext: &Self::NotePlaintextBytes) -> Option<(Self::CompactNotePlaintextBytes, ())> {
        Some((NoteBytesData(plaintext.0), ()))
    }
}

/// The shared secret: the x-coordinate of the agreed point, 32 bytes little-endian. **`None` for the identity**, whose
/// x-coordinate would be the same fixed value for every key pair and so no secret at all.
pub fn shared_secret_x(p: &Affine) -> Option<[u8; 32]> {
    let x: Fq = p.x()?;
    Some(x.into_bigint().to_bytes_le().try_into().expect("32 bytes"))
}

// ---------------------------------------------------------------------------------------------------
// The output record and the scanner
// ---------------------------------------------------------------------------------------------------

/// One output as it sits in a transaction.
#[derive(Clone)]
pub struct Output {
    pub cm: Commitment,
    pub epk: [u8; EPK_LEN],
    /// Byte 0 is the view tag; bytes 1..32 are reserved (zero here).
    pub tag_field: [u8; TAG_FIELD_LEN],
    pub ct: NoteBytesData<CIPHERTEXT_LEN>,
}

impl ShieldedOutput<AgcDomain> for Output {
    fn ephemeral_key(&self) -> EphemeralKeyBytes {
        EphemeralKeyBytes(self.epk)
    }
    fn cmstar(&self) -> &Commitment {
        &self.cm
    }
    fn enc_ciphertext(&self) -> Option<&NoteBytesData<CIPHERTEXT_LEN>> {
        Some(&self.ct)
    }
    fn enc_ciphertext_compact(&self) -> NoteBytesData<PLAINTEXT_LEN> {
        NoteBytesData(self.ct.0[..PLAINTEXT_LEN].try_into().unwrap())
    }
}

impl Output {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(OUTPUT_LEN);
        v.extend_from_slice(&self.cm.0);
        v.extend_from_slice(&self.epk);
        v.extend_from_slice(&self.tag_field);
        v.extend_from_slice(&self.ct.0);
        v
    }

    /// Wallet-side parse: exactly [`OUTPUT_LEN`] bytes or nothing. The node's rule is the same length check.
    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() != OUTPUT_LEN {
            return None;
        }
        Some(Output {
            cm: Commitment(b[..32].try_into().ok()?),
            epk: b[32..64].try_into().ok()?,
            tag_field: b[64..96].try_into().ok()?,
            ct: NoteBytesData(b[96..].try_into().ok()?),
        })
    }

    /// Everything the recipient reads and a relay could alter: `epk`, the tag field and the ciphertext, 120 B. Story 2.4's
    /// circuit binds the same 120 B, laid out as `epk || ciphertext` (its `CT_LEN` = 88) then the tag field; this order is
    /// [`ct_binding`]'s, the labelled alternative.
    ///
    /// ⚠️ Not the order Story 2.4 hashes: for that, [`Output::payment_ct_bytes`] then [`Output::tag_field`].
    pub fn bound_bytes(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(ENCRYPTION_LEN);
        v.extend_from_slice(&self.epk);
        v.extend_from_slice(&self.tag_field);
        v.extend_from_slice(&self.ct.0);
        v
    }

    /// The `ct` argument of Story 2.4's `hash_ciphertext(ct, tag)`: `epk || ciphertext`, [`PAYMENT_CT_LEN`] bytes. The
    /// `tag` argument is [`Output::tag_field`] unchanged.
    pub fn payment_ct_bytes(&self) -> [u8; PAYMENT_CT_LEN] {
        let mut v = [0u8; PAYMENT_CT_LEN];
        v[..EPK_LEN].copy_from_slice(&self.epk);
        v[EPK_LEN..].copy_from_slice(&self.ct.0);
        v
    }
}

/// Encrypt one note to its recipient, the sender's side. Not what a scan costs; needed to build a block.
///
/// Three scalar multiplications: `epk = esk·G` and the ECDH inside the crate, then **a second ECDH here, for the view tag.
/// That third one is this bench's artefact, not a cost a wallet pays:** the crate does not hand its shared secret back, so
/// the bench recomputes it; a sender's wallet would derive the tag from the secret it already has. Nothing timed includes it.
pub fn encrypt(note: &Note) -> Output {
    use zcash_note_encryption::NoteEncryption;
    let enc = NoteEncryption::<AgcDomain>::new(None, note.clone(), ());
    let ct = enc.encrypt_note_plaintext();
    // The bench's third scalar multiplication (above): the same shared secret the crate derived inside `encrypt_note_plaintext`.
    let secret = AgcDomain::ka_agree_enc(enc.esk(), &note.to.pk_d);
    let mut tag_field = [0u8; TAG_FIELD_LEN];
    tag_field[0] = view_tag(&secret);
    Output { cm: note.commitment(), epk: AgcDomain::epk_bytes(enc.epk()).0, tag_field, ct }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanMode {
    /// What Zcash does: a full trial decryption of every output.
    TrialDecryptAll,
    /// D-17: derive the shared secret, compare one byte, decrypt only when it matches.
    ViewTag,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ScanStats {
    pub outputs: usize,
    /// Skipped without a decryption attempt because the bytes do not parse. **What "does not parse" means differs by
    /// mode**, on purpose (a pre-decode in `TrialDecryptAll` would change the cost it exists to measure):
    /// * [`ScanMode::ViewTag`]: a record of the wrong length, **or** an `epk` that is no valid point (the scanner decodes
    ///   `epk` itself to derive the tag).
    /// * [`ScanMode::TrialDecryptAll`]: a record of the wrong length **only**. A bad `epk` is handed to
    ///   `try_note_decryption`, which returns `None`; it is counted in `decrypted_attempts`, not here.
    ///
    /// Either way the output is skipped and never a panic.
    pub malformed: usize,
    /// Outputs handed to the crate's `try_note_decryption` (KDF, AEAD, commitment and `epk` checks): those whose view tag
    /// matched, or, in `TrialDecryptAll`, every well-formed record, including one with a bad `epk`.
    pub decrypted_attempts: usize,
    pub found: usize,
}

pub struct ScanResult {
    /// Indices into the block, with the note read from each.
    pub found: Vec<(usize, Note)>,
    pub stats: ScanStats,
}

/// A wallet's scan of one block's outputs, each given as wire bytes.
pub fn scan_block<B: AsRef<[u8]>>(domain: &AgcDomain, ivk: &Ivk, block: &[B], mode: ScanMode) -> ScanResult {
    let mut found = Vec::new();
    let mut stats = ScanStats { outputs: block.len(), ..Default::default() };
    for (i, raw) in block.iter().enumerate() {
        let Some(out) = Output::from_bytes(raw.as_ref()) else {
            stats.malformed += 1;
            continue;
        };
        if mode == ScanMode::ViewTag {
            let Some(epk) = AgcDomain::epk(&EphemeralKeyBytes(out.epk)) else {
                stats.malformed += 1;
                continue;
            };
            let secret = AgcDomain::ka_agree_dec(ivk, &AgcDomain::prepare_epk(epk));
            if view_tag(&secret) != out.tag_field[0] {
                continue;
            }
        }
        stats.decrypted_attempts += 1;
        // Re-derives the shared secret on the (1/256 + own) outputs that get here; a wallet would hand it over.
        if let Some((note, _to, ())) = try_note_decryption(domain, ivk, &out) {
            stats.found += 1;
            found.push((i, note));
        }
    }
    ScanResult { found, stats }
}

// ---------------------------------------------------------------------------------------------------
// The control: the same ECDH on Curve25519 (README §4). Not part of AGC.
// ---------------------------------------------------------------------------------------------------

pub mod control {
    use curve25519_dalek::montgomery::MontgomeryPoint;

    /// X25519 with a clamped scalar over a constant-time Montgomery ladder (`curve25519-dalek`'s backend
    /// for this CPU). No decompression step: an X25519 public key is an x-coordinate.
    pub fn ecdh(epk: &[u8; 32], scalar: &[u8; 32]) -> [u8; 32] {
        MontgomeryPoint(*epk).mul_clamped(*scalar).0
    }

    pub fn basepoint_mul(scalar: &[u8; 32]) -> [u8; 32] {
        curve25519_dalek::constants::X25519_BASEPOINT.mul_clamped(*scalar).0
    }
}

/// Poly1305's overhead is the AEAD's: exposed so a test can check the ciphertext really is `plaintext + 16`.
pub fn aead_overhead() -> usize {
    let k = ChaCha20Poly1305::new((&[7u8; 32]).into());
    let mut buf = [0u8; 40];
    let tag = k.encrypt_in_place_detached((&[0u8; 12]).into(), &[], &mut buf).unwrap();
    tag.len()
}

pub mod block;

/// ⚠️ **A labelled ALTERNATIVE, not how AGC binds the ciphertext.** The binding AGC has is **Story 2.4's**, in `circuits/payment/`:
/// one in-circuit, domain-tagged Poseidon2 digest per output (`hash_ciphertext` under `TAG_CIPHERTEXT`, over `CT_LEN` bytes of
/// `epk || AEAD ciphertext` then the 32-byte tag field; H-1, D-22), published as the public inputs `ct_recipient` / `ct_change`,
/// and recomputed natively by the node, which rejects on a mismatch (**Stories 2.5 and 2.6**). `bind/payment.sh` measures that.
///
/// This function is the other construction `bind/bind.sh` measured on the superseded `archive/experiments/money-flow/noir/pay`: one transaction-wide
/// BLAKE2b-256, personalised, truncated to 31 bytes, over the `epk || tag field || ciphertext` of every output in order (120 B
/// each, fixed length), big-endian as a Noir `Field` is written, supplied by the node as ONE extra public input. It is recorded
/// only as an input to Story 2.4's pending operator action on the shape of the digests; it would itself be a new public input
/// (Story 2.4's `Ask First`). Were it ever chosen, it would be a consensus hash: collision-resistant, domain-tagged and frozen
/// byte for byte with cross-implementation vectors, never "any hash". `[CANDIDATE]`
pub fn ct_binding(outs: &[&Output]) -> [u8; 32] {
    let mut st = Params::new().hash_length(32).personal(b"AGC_ct_bind").to_state();
    for o in outs {
        st.update(&o.bound_bytes());
    }
    let h = st.finalize();
    let mut f = [0u8; 32];
    f[1..].copy_from_slice(&h.as_bytes()[..31]);
    f
}
