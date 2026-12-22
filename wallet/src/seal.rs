//! Story 22.14 (D-836, L16): **the files beside the wallet are sealed under a key from the seed.** The outbox, `outbox/refused/`, `outbox/abandoned/` and the archive
//! hold payments, and the archive holds what a node said of them. A person with the device, or another local user, who has not the passphrase must not read
//! them as payments. Each payment file and each archive record is `"AGCL" | version u8 = 1 | nonce[24] | ciphertext`, XChaCha20-Poly1305 under a key derived
//! from the wallet's seed entropy ([`LocalKey`]), with the four magic bytes and the version as the associated data.
//!
//! * ⛔ The associated data does NOT name the file: a file moved to `abandoned/x.1.agcpay` or to the archive stays readable.
//! * What sealing cannot hide: that the files exist, how many, their sizes (a sealed payment is [`SEAL_OVERHEAD`] bytes longer than its wire, so a one-input,
//!   a two-input and a first payment are told apart by size), their times, the directory a file sits in, the `.unanswered` marker names. `docs/security/wallet-threat-model.md`
//!   says so, with the reason. `[CANDIDATE]`: a local file format, not a consensus one, and not audited.
//! * A file written before this story is plain, is read as it is everywhere, and is **never rewritten** by any command.
//! * The name of a payment file is keyed ([`keyed_name`]), so it cannot be matched against the payments of the chain.
use crate::pair_pay::{shape_of_len, WIRE_LEN, WIRE_LEN_FIRST, WIRE_LEN_TWO, WIRE_LEN_TWO_FIRST};
use blake2b_simd::Params;
use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    XChaCha20Poly1305, XNonce,
};
use rand::RngCore;
use std::path::Path;
use zeroize::Zeroizing;

/// The first four bytes of a sealed file. A plain payment never begins with them: its first byte is the first byte of a BN254 root, at most `0x30`.
pub const MAGIC: &[u8; 4] = b"AGCL";
/// The format version.
pub const VERSION: u8 = 1;
const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;
/// What a sealed file adds to its plaintext: the magic, the version, the nonce and the tag.
pub const SEAL_OVERHEAD: usize = 4 + 1 + NONCE_LEN + TAG_LEN;

/// The key of the local files, from the wallet's seed entropy. No `Debug`, no `Clone`.
pub struct LocalKey(Zeroizing<[u8; 32]>);

impl LocalKey {
    /// `BLAKE2b-256`, personalised `AGC_local_key`, keyed by the entropy, over `files-v1`.
    pub fn of_entropy(entropy: &[u8]) -> LocalKey {
        let h = Params::new().hash_length(32).personal(b"AGC_local_key").key(entropy).hash(b"files-v1");
        let mut k = [0u8; 32];
        k.copy_from_slice(h.as_bytes());
        LocalKey(Zeroizing::new(k))
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new(self.0.as_slice().into())
    }

    fn aad() -> [u8; 5] {
        let mut a = [0u8; 5];
        a[..4].copy_from_slice(MAGIC);
        a[4] = VERSION;
        a
    }

    /// Seals `plain` under a fresh random nonce.
    pub fn seal(&self, plain: &[u8]) -> Vec<u8> {
        let mut nonce = [0u8; NONCE_LEN];
        rand::rngs::OsRng.fill_bytes(&mut nonce);
        let ct = self
            .cipher()
            .encrypt(XNonce::from_slice(&nonce), Payload { msg: plain, aad: &Self::aad() })
            .expect("an AEAD seal of a short message cannot fail");
        let mut out = Vec::with_capacity(SEAL_OVERHEAD + plain.len());
        out.extend_from_slice(MAGIC);
        out.push(VERSION);
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&ct);
        out
    }

    /// Opens a sealed file's bytes. A changed byte anywhere, a truncation, a wrong version and a wrong key are each [`SealError::Tampered`].
    pub fn open(&self, bytes: &[u8]) -> Result<Vec<u8>, SealError> {
        if !is_sealed(bytes) || bytes.len() < SEAL_OVERHEAD || bytes[4] != VERSION {
            return Err(SealError::Tampered);
        }
        let nonce = &bytes[5..5 + NONCE_LEN];
        self.cipher().decrypt(XNonce::from_slice(nonce), Payload { msg: &bytes[5 + NONCE_LEN..], aad: &Self::aad() }).map_err(|_| SealError::Tampered)
    }
}

/// Why a sealed file was not opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SealError {
    /// A sealed file and no key was given.
    NeedsKey,
    /// The tag failed, or the file is cut short, or names another version.
    Tampered,
}

/// Whether `bytes` begin with the magic of a sealed file.
pub fn is_sealed(bytes: &[u8]) -> bool {
    bytes.len() >= MAGIC.len() && &bytes[..MAGIC.len()] == MAGIC
}

/// The two lengths a payment file of `file_len` bytes can hold: `file_len` if it is plain, `file_len - SEAL_OVERHEAD` if it is sealed (`None` below the overhead).
pub fn payment_len(file_len: u64) -> [Option<usize>; 2] {
    let plain = usize::try_from(file_len).ok();
    [plain, plain.and_then(|n| n.checked_sub(SEAL_OVERHEAD))]
}

/// The name of a payment file: 8 bytes (16 hex digits) of `BLAKE2b`, personalised `AGC_local_name` and keyed by the local key, over the wire bytes. Two wallets
/// name one payment differently, and no one who lacks the key can match a file name to a payment of the chain.
pub fn keyed_name(key: &LocalKey, wire: &[u8]) -> String {
    let h = Params::new().hash_length(8).personal(b"AGC_local_name").key(key.0.as_slice()).hash(wire);
    h.as_bytes().iter().map(|b| format!("{b:02x}")).collect()
}

/// What a read of a payment file found.
#[derive(Debug, PartialEq, Eq)]
pub enum Opened {
    /// The wire bytes, of one of the four payment lengths.
    Payment(Vec<u8>),
    /// Not a payment: the length it has once opened (the file's own length where it is not sealed or too large to be one).
    NotAPayment(usize),
}

/// Why a payment file was not read.
#[derive(Debug)]
pub enum ReadError {
    Io(std::io::Error),
    /// Sealed, and no key was given.
    NeedsKey,
    /// Sealed, and it does not open.
    Tampered,
}

impl ReadError {
    /// The sentence for `path`.
    pub fn words(&self, path: &Path) -> String {
        match self {
            ReadError::Io(e) => format!("{}: {e}", path.display()),
            ReadError::NeedsKey => crate::words::sealed_needs_unlock(path),
            ReadError::Tampered => crate::words::seal_tampered(path),
        }
    }
}

/// The longest file a payment file can be: the longest payment, sealed.
const MAX_FILE: u64 = (max4(WIRE_LEN, WIRE_LEN_FIRST, WIRE_LEN_TWO, WIRE_LEN_TWO_FIRST) + SEAL_OVERHEAD) as u64;

const fn max4(a: usize, b: usize, c: usize, d: usize) -> usize {
    let ab = if a > b { a } else { b };
    let cd = if c > d { c } else { d };
    if ab > cd {
        ab
    } else {
        cd
    }
}

/// **The one reader of a payment file.** A file larger than the longest sealed payment, or not a regular file, is not read at all. A sealed file is opened with
/// `key`; with `None` it is [`ReadError::NeedsKey`], never taken for a non-payment. A plain file is read as it is, with either `key`, and never rewritten. The
/// size gate is applied to the OPENED length, so a sealed file is told "not a payment" only after it has been opened.
pub fn read_payment_file(path: &Path, key: Option<&LocalKey>) -> Result<Opened, ReadError> {
    use std::io::Read;
    let meta = std::fs::metadata(path).map_err(ReadError::Io)?;
    if !meta.is_file() || meta.len() > MAX_FILE {
        return Ok(Opened::NotAPayment(usize::try_from(meta.len()).unwrap_or(usize::MAX)));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path).and_then(|f| f.take(MAX_FILE + 1).read_to_end(&mut bytes)).map_err(ReadError::Io)?;
    let plain = if is_sealed(&bytes) {
        match key {
            None => return Err(ReadError::NeedsKey),
            Some(k) => k.open(&bytes).map_err(|_| ReadError::Tampered)?,
        }
    } else {
        bytes
    };
    Ok(if shape_of_len(plain.len()).is_some() { Opened::Payment(plain) } else { Opened::NotAPayment(plain.len()) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> LocalKey {
        LocalKey::of_entropy(&[7u8; 16])
    }

    #[test]
    fn round_trip_and_two_seals_differ() {
        let k = key();
        let plain = vec![0x11u8; 751];
        let (a, b) = (k.seal(&plain), k.seal(&plain));
        assert_eq!(a.len(), plain.len() + SEAL_OVERHEAD);
        assert_ne!(a, b, "a fresh nonce for every seal");
        assert_eq!(k.open(&a).unwrap(), plain);
        assert_eq!(k.open(&k.seal(&[])).unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn every_region_flipped_and_every_truncation_is_refused() {
        let k = key();
        let sealed = k.seal(&[9u8; 40]);
        for at in [0usize, 3, 4, 5, 20, 28, 29, 40, sealed.len() - 1] {
            let mut t = sealed.clone();
            t[at] ^= 1;
            assert_eq!(k.open(&t), Err(SealError::Tampered), "byte {at}");
        }
        for n in 0..=SEAL_OVERHEAD - 1 {
            assert_eq!(k.open(&sealed[..n]), Err(SealError::Tampered), "cut to {n}");
        }
        assert_eq!(k.open(&sealed[..sealed.len() - 1]), Err(SealError::Tampered));
        assert_eq!(LocalKey::of_entropy(&[8u8; 16]).open(&sealed), Err(SealError::Tampered));
    }

    #[test]
    fn a_plain_payment_never_begins_with_the_magic() {
        assert!(crate::pair_pay::BN254_FR_MODULUS_BE[0] < MAGIC[0]);
    }

    #[test]
    fn the_name_is_keyed() {
        let (a, b) = (LocalKey::of_entropy(&[1u8; 16]), LocalKey::of_entropy(&[2u8; 16]));
        let wire = [5u8; 751];
        assert_eq!(keyed_name(&a, &wire).len(), 16);
        assert_eq!(keyed_name(&a, &wire), keyed_name(&a, &wire));
        assert_ne!(keyed_name(&a, &wire), keyed_name(&b, &wire));
    }

    #[test]
    fn payment_len_gives_both_readings() {
        assert_eq!(payment_len(751 + 45), [Some(796), Some(751)]);
        assert_eq!(payment_len(10), [Some(10), None]);
    }
}
