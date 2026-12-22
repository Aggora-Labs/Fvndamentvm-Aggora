//! Story 24.7 (D-848 item 2, as D-901 amends it): the pair-key format. A hybrid handshake (ML-KEM-512 and Grumpkin) once per payer and payee, then a key and a
//! tag per output from the pair key and a counter. `docs/note-encryption.md`, section "The pair-key format (D-848)", is the authority and was written first.
//!
//! ⛔ **Beside the running path.** No `agc-wallet` command, no `send`, no `scan` and no node reaches this file: the wallet's payments are the D-234 format
//! (`enc.rs`) until Story 24.7a. The handshake trailer is bound by no proof until then.
//!
//! ```text
//! trailer  = epk 32 | kem_ct 768
//! pair_key = BLAKE2b-256("AGC_pair_v1", ss_kem | ss_dh | kem_ct | epk | pk | pk_d | ek)
//! key_n    = BLAKE2b-256("AGC_pair_key", pair_key | n u64 LE | cm)       tag_n  = BLAKE2b-256("AGC_pair_tag", pair_key | n u64 LE)[0..4]
//! key_chg  = BLAKE2b-256(key = change secret, "AGC_chg_key", cm)         tag_chg = BLAKE2b-256(key = change secret, "AGC_chg_tag", cm)[0..4]
//! ct       = (value u64 LE | rseed 32) XOR enc::keystream(key)           accept = Poseidon2(TAG_NOTE, pk, value, note_r(rseed), epoch) == cm
//! ```
//!
//! `[CANDIDATE]`. Nothing is audited (I-9); AGC is not called quantum-safe (D-844). **Constant time is not claimed (DW-814, extended to this file):** `ark-ec`'s
//! scalar multiplication is variable-time on `ivk` and `esk`, and the constant-time intent of the `ml-kem` crate was not checked.
use crate::enc::{decode_epk, keystream, note_r, shared_secret_x};
use crate::hash::{Field, HashError, Hasher};
use crate::keys::{address_version, Address, KeyError, Keys};
use agc_constants::Network;
use ark_ec::{CurveGroup, PrimeGroup};
use ark_ff::{PrimeField, Zero};
use ark_grumpkin::{Fr as Scalar, Projective};
use ark_serialize::CanonicalSerialize;
use blake2b_simd::Params;
use ml_kem::{Decapsulate, DecapsulationKey, Encapsulate, EncapsulationKey, KeyExport, MlKem512};
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, Zeroizing};

/// FIPS 203, ML-KEM-512. Each is asserted against the implementation by `story_24_7_ml_kem_512_sizes_and_the_acvp_vectors`.
pub const EK_LEN: usize = 800;
pub const DK_LEN: usize = 1_632;
pub const KEM_CT_LEN: usize = 768;
pub const KEM_SS_LEN: usize = 32;
pub use crate::enc::{CT_LEN, EPK_LEN};
/// The handshake trailer: the Grumpkin `epk` then the ML-KEM ciphertext.
pub const TRAILER_LEN: usize = EPK_LEN + KEM_CT_LEN;
/// `version | pk | pk_d | ek | checksum`, before base58.
pub const PAIR_ADDRESS_LEN: usize = 1 + 32 + 32 + EK_LEN + 4;
/// The longest base58 text of [`PAIR_ADDRESS_LEN`] bytes: a longer string is refused before it is decoded (decoding is quadratic).
pub const PAIR_ADDRESS_TEXT_MAX: usize = 1_188;
/// The recipient's tag (D-848 item 2).
pub const RECIPIENT_TAG_LEN: usize = 4;
/// The change tag: the SAME width (D-904 item 4, D-907 item 1), or the width would say which output is the change.
pub const CHANGE_TAG_LEN: usize = 4;
const _: () = assert!(RECIPIENT_TAG_LEN == CHANGE_TAG_LEN && TRAILER_LEN == 800 && PAIR_ADDRESS_LEN == 869);

const VALUE_LEN: usize = 8;
const RSEED_LEN: usize = 32;
const _: () = assert!(VALUE_LEN + RSEED_LEN == CT_LEN);

/// A pair key: the secret one payer and one payee share. Wiped on drop.
pub type PairKey = Zeroizing<[u8; 32]>;

#[derive(Debug, thiserror::Error)]
pub enum PairError {
    #[error("{0}")]
    Key(#[from] KeyError),
    #[error("{0}")]
    Hash(#[from] HashError),
    /// A trailer that cannot be read. One made for another wallet is NOT this: it reads, and its pair key opens nothing.
    #[error("that is not a handshake trailer: {0}")]
    BadTrailer(&'static str),
}

// ---- the pair address ------------------------------------------------------------------------------------------------------------------------

/// The public half of a wallet in this format: what a payer needs. 869 B before base58.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct PairAddress {
    pub pk: Field,
    pub pk_d: [u8; 32],
    /// The ML-KEM-512 encapsulation key.
    pub ek: [u8; EK_LEN],
}

impl PairAddress {
    pub fn to_text(&self, network: Network) -> String {
        let mut b = Vec::with_capacity(PAIR_ADDRESS_LEN);
        b.push(address_version(network));
        b.extend_from_slice(&self.pk);
        b.extend_from_slice(&self.pk_d);
        b.extend_from_slice(&self.ek);
        let sum = checksum(&b);
        b.extend_from_slice(&sum);
        bs58::encode(b).into_string()
    }

    /// Parses an address for a wallet acting on `network`: an address of another network is refused by name.
    pub fn from_text_for(s: &str, network: Network) -> Result<PairAddress, KeyError> {
        let (a, named) = PairAddress::from_text(s)?;
        if named != network {
            return Err(KeyError::WrongNetwork { address: named, wallet: network });
        }
        Ok(a)
    }

    /// Parses an address and says which network it names. Every part is checked, the encapsulation key by FIPS 203's input check (section 7.2).
    pub fn from_text(s: &str) -> Result<(PairAddress, Network), KeyError> {
        let s = s.trim();
        if s.len() > PAIR_ADDRESS_TEXT_MAX {
            return Err(KeyError::BadAddress("wrong length"));
        }
        let b = bs58::decode(s).into_vec().map_err(|_| KeyError::BadAddress("not base58"))?;
        if b.len() != PAIR_ADDRESS_LEN {
            return Err(KeyError::BadAddress("wrong length"));
        }
        let network = crate::keys::network_of_version(b[0]).ok_or(KeyError::BadAddress("unknown version"))?;
        let body = PAIR_ADDRESS_LEN - 4;
        if checksum(&b[..body]) != b[body..] {
            return Err(KeyError::BadAddress("checksum mismatch"));
        }
        let pk: Field = b[1..33].try_into().expect("32 bytes");
        let pk_d: [u8; 32] = b[33..65].try_into().expect("32 bytes");
        // `pk` and `pk_d` are held to the checks every address of this wallet is.
        Address::check(&pk, &pk_d)?;
        let ek: [u8; EK_LEN] = b[65..body].try_into().expect("800 bytes");
        encapsulation_key(&ek)?;
        Ok((PairAddress { pk, pk_d, ek }, network))
    }
}

fn checksum(b: &[u8]) -> [u8; 4] {
    let d = Sha256::digest(Sha256::digest(b));
    [d[0], d[1], d[2], d[3]]
}

/// FIPS 203's encapsulation-key check: every coefficient is below `q` (the crate re-encodes and compares).
fn encapsulation_key(ek: &[u8; EK_LEN]) -> Result<EncapsulationKey<MlKem512>, KeyError> {
    let bytes = ml_kem::array::Array::try_from(&ek[..]).map_err(|_| KeyError::BadAddress("wrong encapsulation key length"))?;
    EncapsulationKey::<MlKem512>::new(&bytes).map_err(|_| KeyError::BadAddress("the encapsulation key fails FIPS 203's input check"))
}

// ---- the receiving keys ------------------------------------------------------------------------------------------------------------------------

/// Everything a payee needs to find what it is paid: all of it from the seed, none of it from `sk`.
#[derive(Clone)]
pub struct PairKeys {
    address: PairAddress,
    ivk: Zeroizing<[u8; 32]>,
    dk: DecapsulationKey<MlKem512>,
    change: Zeroizing<[u8; 32]>,
}

impl PairKeys {
    /// The receiving keys of `network` for this seed. `pk`, the public key a note commits to, comes from the wallet's [`Keys`]; no secret here does.
    pub fn from_entropy(entropy: &[u8], network: Network, h: &mut Hasher) -> Result<PairKeys, PairError> {
        Ok(Keys::from_entropy(entropy, network, h)?.pair_keys().clone())
    }

    /// Builds the receiving keys from the wallet's public keys, its view key and the seed ([`Keys`] calls this; nothing here reads `sk`).
    pub(crate) fn build(public: &Address, ivk: &[u8; 32], entropy: &[u8], network: Network) -> Result<PairKeys, KeyError> {
        let kem_seed = Keys::kem_seed(entropy, network)?;
        let mut seed = ml_kem::array::Array::try_from(&kem_seed[..]).expect("64 bytes");
        let dk = DecapsulationKey::<MlKem512>::from_seed(seed);
        seed.as_mut_slice().zeroize();
        let ek: [u8; EK_LEN] = dk.encapsulation_key().to_bytes().as_slice().try_into().expect("800 bytes");
        Ok(PairKeys {
            address: PairAddress { pk: public.pk, pk_d: public.pk_d, ek },
            ivk: Zeroizing::new(*ivk),
            dk,
            change: Keys::change_secret(entropy, network)?,
        })
    }

    pub fn address(&self) -> &PairAddress {
        &self.address
    }

    /// The change secret: for [`seal_change`] and the scan. Never printed.
    pub fn change_secret(&self) -> &[u8; 32] {
        &self.change
    }

    /// The payee's half of a handshake: the pair key of this trailer. ⛔ A trailer made for another wallet also gives a key (ML-KEM's implicit rejection never
    /// fails): it is not a success, and only a commitment that opens under it makes it a pair.
    pub fn accept(&self, trailer: &[u8]) -> Result<PairKey, PairError> {
        if trailer.len() != TRAILER_LEN {
            return Err(PairError::BadTrailer("wrong length"));
        }
        let epk: [u8; EPK_LEN] = trailer[..EPK_LEN].try_into().expect("32 bytes");
        let kem_ct: &[u8; KEM_CT_LEN] = trailer[EPK_LEN..].try_into().expect("768 bytes");
        let point = decode_epk(&epk, None).ok_or(PairError::BadTrailer("epk is not a usable Grumpkin point"))?;
        let ivk = Scalar::from_be_bytes_mod_order(&self.ivk[..]);
        let ss_dh = Zeroizing::new(shared_secret_x(&(*point.get() * ivk).into_affine()).ok_or(PairError::BadTrailer("the agreed point is the identity"))?);
        let ct = ml_kem::array::Array::try_from(&kem_ct[..]).expect("768 bytes");
        let mut ss = self.dk.decapsulate(&ct);
        let mut ss_kem = Zeroizing::new([0u8; KEM_SS_LEN]);
        ss_kem.copy_from_slice(ss.as_slice());
        ss.as_mut_slice().zeroize();
        let a = &self.address;
        Ok(combine(&ss_kem, &ss_dh, kem_ct, &epk, &a.pk, &a.pk_d, &a.ek))
    }
}

// ---- the handshake ------------------------------------------------------------------------------------------------------------------------------

/// The combiner (X-Wing's shape): both shared secrets and the whole transcript. Every input has a fixed length.
#[allow(clippy::too_many_arguments)]
pub fn combine(
    ss_kem: &[u8; KEM_SS_LEN],
    ss_dh: &[u8; 32],
    kem_ct: &[u8; KEM_CT_LEN],
    epk: &[u8; EPK_LEN],
    pk: &Field,
    pk_d: &[u8; 32],
    ek: &[u8; EK_LEN],
) -> PairKey {
    let mut st = Params::new().hash_length(32).personal(b"AGC_pair_v1").to_state();
    for part in [&ss_kem[..], &ss_dh[..], &kem_ct[..], &epk[..], &pk[..], &pk_d[..], &ek[..]] {
        st.update(part);
    }
    let mut out = Zeroizing::new([0u8; 32]);
    out.copy_from_slice(st.finalize().as_bytes());
    out
}

/// What the payer sends and what it keeps.
pub struct Handshake {
    /// `epk | kem_ct`, on the wire.
    pub trailer: [u8; TRAILER_LEN],
    /// Kept by the payer, never sent.
    pub pair_key: PairKey,
}

/// The payer's half: a FRESH `esk` and FRESH encapsulation randomness from the operating system, every time (D-901 item 3). Nothing here comes from a seed.
pub fn handshake(to: &PairAddress) -> Result<Handshake, PairError> {
    use rand::RngCore;
    let ek = encapsulation_key(&to.ek)?;
    let esk = loop {
        let mut b = Zeroizing::new([0u8; 64]);
        rand::rngs::OsRng.fill_bytes(&mut b[..]);
        let s = Scalar::from_le_bytes_mod_order(&b[..]);
        if !s.is_zero() {
            break s;
        }
    };
    let (ct, mut ss) = ek.encapsulate();
    let out = finish(to, esk, ct.as_slice(), ss.as_slice());
    ss.as_mut_slice().zeroize();
    out
}

/// For known answers: a handshake under CHOSEN randomness. ⛔ A repeated choice repeats the pair key. It exists only under the `test-esk` feature (DW-819's rule),
/// which no release profile and no dependent crate enables.
#[doc(hidden)]
#[cfg(feature = "test-esk")]
pub fn handshake_chosen(to: &PairAddress, esk_le: &[u8], m: &[u8; 32]) -> Result<Handshake, PairError> {
    let ek = encapsulation_key(&to.ek)?;
    let s = Scalar::from_le_bytes_mod_order(esk_le);
    let esk = if s.is_zero() { Scalar::from(1u64) } else { s };
    let (ct, mut ss) = ek.encapsulate_deterministic(&(*m).into());
    let out = finish(to, esk, ct.as_slice(), ss.as_slice());
    ss.as_mut_slice().zeroize();
    out
}

fn finish(to: &PairAddress, esk: Scalar, ct: &[u8], ss: &[u8]) -> Result<Handshake, PairError> {
    let mut ss_kem = Zeroizing::new([0u8; KEM_SS_LEN]);
    ss_kem.copy_from_slice(ss);
    let pk_d = decode_epk(&to.pk_d, None).ok_or(KeyError::BadAddress("pk_d is not a valid Grumpkin point"))?;
    let mut epk = [0u8; EPK_LEN];
    (Projective::generator() * esk).into_affine().serialize_compressed(&mut epk[..]).expect("a compressed Grumpkin point is 32 bytes");
    let ss_dh = Zeroizing::new(shared_secret_x(&(*pk_d.get() * esk).into_affine()).ok_or(KeyError::BadAddress("the agreed point is the identity"))?);
    let kem_ct: [u8; KEM_CT_LEN] = ct.try_into().expect("768 bytes");
    let pair_key = combine(&ss_kem, &ss_dh, &kem_ct, &epk, &to.pk, &to.pk_d, &to.ek);
    let mut trailer = [0u8; TRAILER_LEN];
    trailer[..EPK_LEN].copy_from_slice(&epk);
    trailer[EPK_LEN..].copy_from_slice(&kem_ct);
    Ok(Handshake { trailer, pair_key })
}

// ---- per output ------------------------------------------------------------------------------------------------------------------------------------

/// One output of this format: the commitment, the 40 B ciphertext and the 4 B tag. Nothing in it says which slot it is in or whose it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairOutput {
    pub commitment: Field,
    pub ciphertext: [u8; CT_LEN],
    pub tag: [u8; RECIPIENT_TAG_LEN],
}

/// What an output that opened holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plain {
    pub value: u64,
    pub rseed: [u8; RSEED_LEN],
    pub r: Field,
}

fn blake(personal: &[u8], key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut p = Params::new();
    p.hash_length(32).personal(personal);
    if !key.is_empty() {
        p.key(key);
    }
    let mut st = p.to_state();
    for part in parts {
        st.update(part);
    }
    st.finalize().as_bytes().try_into().expect("32 bytes")
}

/// The tag of counter `n`: what a payee looks for. It does not depend on the output, so a repeated counter repeats it.
pub fn recipient_tag(pair_key: &[u8; 32], n: u64) -> [u8; RECIPIENT_TAG_LEN] {
    blake(b"AGC_pair_tag", &[], &[pair_key, &n.to_le_bytes()])[..RECIPIENT_TAG_LEN].try_into().expect("4 bytes")
}

/// The key of counter `n`'s output. ⛔ It binds the commitment, so a repeated counter never repeats a keystream.
pub fn recipient_key(pair_key: &[u8; 32], n: u64, cm: &Field) -> PairKey {
    Zeroizing::new(blake(b"AGC_pair_key", &[], &[pair_key, &n.to_le_bytes(), cm]))
}

/// The change tag: a keyed hash of the commitment, so it never repeats.
pub fn change_tag(change_secret: &[u8; 32], cm: &Field) -> [u8; CHANGE_TAG_LEN] {
    blake(b"AGC_chg_tag", change_secret, &[cm])[..CHANGE_TAG_LEN].try_into().expect("4 bytes")
}

/// The change key.
pub fn change_key(change_secret: &[u8; 32], cm: &Field) -> PairKey {
    Zeroizing::new(blake(b"AGC_chg_key", change_secret, &[cm]))
}

fn xor_stream(key: &[u8; 32], data: &[u8; CT_LEN]) -> [u8; CT_LEN] {
    let ks = Zeroizing::new(keystream(key));
    let mut out = [0u8; CT_LEN];
    for i in 0..CT_LEN {
        out[i] = data[i] ^ ks[i];
    }
    out
}

fn plaintext(value: u64, rseed: &[u8; RSEED_LEN]) -> Zeroizing<[u8; CT_LEN]> {
    let mut p = Zeroizing::new([0u8; CT_LEN]);
    p[..VALUE_LEN].copy_from_slice(&value.to_le_bytes());
    p[VALUE_LEN..].copy_from_slice(rseed);
    p
}

/// The recipient's output of the pair's payment `n`, a note of `value` paid to `pk`. `rseed` is 32 fresh random bytes, as in the running format.
#[allow(clippy::too_many_arguments)]
pub fn seal_recipient(h: &mut Hasher, pair_key: &[u8; 32], n: u64, pk: &Field, value: u64, rseed: &[u8; 32], epoch: u32) -> Result<PairOutput, HashError> {
    let cm = h.note(pk, value, &note_r(rseed), epoch)?;
    let ciphertext = xor_stream(&recipient_key(pair_key, n, &cm), &plaintext(value, rseed));
    Ok(PairOutput { commitment: cm, ciphertext, tag: recipient_tag(pair_key, n) })
}

/// A change output: found later by the change secret alone, with no handshake and no counter.
pub fn seal_change(h: &mut Hasher, change_secret: &[u8; 32], pk: &Field, value: u64, rseed: &[u8; 32], epoch: u32) -> Result<PairOutput, HashError> {
    let cm = h.note(pk, value, &note_r(rseed), epoch)?;
    let ciphertext = xor_stream(&change_key(change_secret, &cm), &plaintext(value, rseed));
    Ok(PairOutput { commitment: cm, ciphertext, tag: change_tag(change_secret, &cm) })
}

/// A sweep's zero change: sealed under a change secret drawn now and thrown away, so nobody holds it.
pub fn seal_change_nobody_holds(h: &mut Hasher, pk: &Field, value: u64, rseed: &[u8; 32], epoch: u32) -> Result<PairOutput, HashError> {
    use rand::RngCore;
    let mut secret = Zeroizing::new([0u8; 32]);
    rand::rngs::OsRng.fill_bytes(&mut secret[..]);
    seal_change(h, &secret, pk, value, rseed, epoch)
}

/// The authentication, as in D-234: decrypt, recompute the commitment from the plaintext and this wallet's `pk`, compare. `None` is "not this key".
fn open(h: &mut Hasher, key: &[u8; 32], pk: &Field, out: &PairOutput, epoch: u32) -> Result<Option<Plain>, HashError> {
    let p = Zeroizing::new(xor_stream(key, &out.ciphertext));
    let value = u64::from_le_bytes(p[..VALUE_LEN].try_into().expect("8 bytes"));
    let rseed: [u8; RSEED_LEN] = p[VALUE_LEN..].try_into().expect("32 bytes");
    let r = note_r(&rseed);
    Ok((h.note(pk, value, &r, epoch)? == out.commitment).then_some(Plain { value, rseed, r }))
}

/// Opens an output as the pair's payment `n`. The caller filters on the tag; only the commitment accepts.
pub fn open_recipient(h: &mut Hasher, pair_key: &[u8; 32], n: u64, pk: &Field, out: &PairOutput, epoch: u32) -> Result<Option<Plain>, HashError> {
    open(h, &recipient_key(pair_key, n, &out.commitment), pk, out, epoch)
}

/// Opens an output as this wallet's change.
pub fn open_change(h: &mut Hasher, change_secret: &[u8; 32], pk: &Field, out: &PairOutput, epoch: u32) -> Result<Option<Plain>, HashError> {
    open(h, &change_key(change_secret, &out.commitment), pk, out, epoch)
}
