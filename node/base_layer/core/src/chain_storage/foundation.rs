// Copyright 2026. The AggoraCoin Project
//
// Story 8.3: **the Foundation account, the 16th `AgcTable`, written once at genesis** (`docs/mechanisms.md` §6.1; D-66 §§9, 14-21;
// D-79). Two facts and nothing else:
//
// * **a plaintext public balance** (not a note commitment: that is what lets consensus compute the spill at all, D-66 F9/B), which
//   is **zero at genesis**; and
// * **a threshold signer set `{signers, threshold}`**, holding the founder's one key at 1-of-1 (`FOUNDATION_SIGNER_THRESHOLD`), in a format
//   that already holds m-of-n, so a future council is a configuration change and **not a fork**. Deliberately unlike a city, which
//   D-45 fixes at exactly one key.
//
// ⛔ **Story 8.4: the balance now MUTATES, once per epoch, and only at an epoch boundary.** The signer set is still write-once
// (`write_genesis` is the only path that puts it). The balance changes in exactly one function, `settle_boundary`, called by the
// block whose height is a multiple of the account's epoch length (`agc_blocks_per_epoch(network)`, Story 8.7a) (and by the genesis, height 0), inside that block's one batch: mint if the
// year turns, decay, split the decay across the epoch's 300 cities (`phase1_math::foundation`, Story 8.2: the one copy of the
// arithmetic). `rollback_to` is its exact inverse. Three rows are written at a boundary and none at any other block:
// the balance, the `settled` pointer (the height of the last boundary applied: the 8th `check_aligned` engine's tip), and the
// **before-image** of the balance under `journal_key(height)`. The 300 city counters need no new journal: `CityJournal` already
// holds their before-images (D-66 §21).
// ⛔ **Story 8.5: the balance also DECREMENTS, when the director pays a person** (`FoundationPayment`, `mechanisms.md` §6.6): a
// payment moves value out of the public balance into a NOTE for the recipient, and mints nothing (the coins were minted at the year
// boundary). It writes only in a block that carries a payment: three rows (the balance, the `paid` counter (the next payment's
// sequence number, and the number of Foundation notes in the tree) and a before-image under `payment_journal_key(height)`), plus
// one public record per payment under `payment_record_key(seq)`.
// `rollback_payments_at` is its exact inverse. In a boundary block the boundary settles FIRST, then the payments (design note 6).
// ⛔ **Not a city, not a treasury** (D-66 §18): no roster row, and `MONTHLY_COMMITMENT_CAP` is a city rule that is NOT ported here.
// ⭐ **Story 23.4 (D-844, D-846): every Foundation signer key is a 64-byte HYBRID key** (`ed25519_pk ‖ slh_pk`, `mechanisms.md` §1.5), and a
// payment or a term seal carries 7,920-byte hybrid signatures, at most `MAX_FOUNDATION_SIGNATURES` of them.
// ⭐ **The Ed25519 half of the genesis signer on MainNet is the founder's real key** (DW-500, D-210): `FOUNDATION_GENESIS_SIGNER_KEY`, the raw point of
// `Public_keys/Mainnet_Keys/id_ed25519_foundationKey.pub`, 1-of-1. **TestNet has its own** (D-212 §4): `FOUNDATION_GENESIS_SIGNER_KEY_TESTNET`,
// `Public_keys/Testnet_Keys/testnet_foundation_key.pub`, 1-of-1. Every other network (LocalNet without the feature, and any network this fork does
// not launch) keeps `placeholder_signer`, a hash-to-point output whose private half nobody knows, like the city keys.
// ⛔ **On every network the SLH-DSA half is a PLACEHOLDER** (`placeholder_slh_half`: the hash of a public label), for which nobody holds a secret:
// until Story 23.8 replaces it, **no Foundation signature verifies on MainNet or TestNet**, whatever the Ed25519 key signs.
use std::sync::{Arc, OnceLock};

use curve25519_dalek::edwards::CompressedEdwardsY;
use tari_common::configuration::Network;
use phase1_math::{key_halves, HybridPublicKey, HYBRID_ED25519_KEY_BYTES, HYBRID_KEY_BYTES, HYBRID_SIGNATURE_BYTES};
use sha2::{Digest, Sha256};

#[cfg(any(test, feature = "fault-injection"))]
use crate::chain_storage::kv::ChainStateLmdb;
#[cfg(test)]
use crate::chain_storage::kv::MemKvStore;
use crate::{
    chain_storage::{
        authority_sig::{self, HybridSecret},
        key_check::usable_hybrid_key,
        kv::{KvStore, StoreError},
        poseidon2::{self, Field, Poseidon2},
    },
    validation::payment::{is_canonical_field, TAG_FIELD_LEN},
};

/// Story 8.7d (D-206): the LocalNet signer's published seed and signing helper. Compiled ONLY under the `localnet-foundation-signer`
/// feature, which no release profile enables, so a default-features build cannot resolve the seed (and a CI step greps the release
/// binary for its bytes).
#[cfg(feature = "localnet-foundation-signer")]
pub mod localnet_signer;

/// **Story 10.2 (D-208, D-211, D-215): the Foundation's term decision, carried in a block** as a seal and chunks, and its state
/// (the pending seal and the received chunks) in this table. A child of this module because it owns rows of the Foundation account.
pub mod rekey;
pub mod term;

/// ⭐ Story 23.4 (D-844): a Foundation signer's key, the 64-byte hybrid key `ed25519_pk ‖ slh_pk` (`mechanisms.md` §1.5).
pub type SignerKey = HybridPublicKey;
/// A Foundation signature: the 7,920-byte hybrid signature `ed25519_sig ‖ slh_sig` (`mechanisms.md` §1.5).
pub type FoundationSignature = [u8; HYBRID_SIGNATURE_BYTES];
/// One signature of an item on the wire: the signer index (4) and the signature. 7,924 bytes.
pub const FOUNDATION_SIGNATURE_WIRE_BYTES: usize = 4 + HYBRID_SIGNATURE_BYTES;

/// The signer-set row, and the balance row.
const SIGNERS_KEY: [u8; 1] = [0x00];
const BALANCE_KEY: [u8; 1] = [0x01];
/// Story 8.4: the height of the last epoch boundary applied (8 bytes, big-endian). Absent only between `write_genesis` and the
/// genesis's own boundary, which are one batch.
const SETTLED_KEY: [u8; 1] = [0x02];
/// Story 8.4: the before-image of the balance at a boundary: `0x10 ‖ height (8, BE)`. Nine bytes, so no other key can collide.
fn journal_key(height: u64) -> [u8; 9] {
    let mut k = [0x10u8; 9];
    k[1..].copy_from_slice(&height.to_be_bytes());
    k
}

/// Story 8.5: the number of payments made (8 bytes, big-endian): the next payment's `seq`. Absent means zero.
const PAID_KEY: [u8; 1] = [0x03];
// Row prefixes in this table: 0x00 signers, 0x01 balance, 0x02 settled, 0x03 paid, 0x10 boundary before-image, 0x20 payment
// before-image, 0x30 payment record. Keys of 9 bytes (0x10/0x20/0x30 ‖ 8) never collide with the 1-byte keys or with each other.
/// Story 8.5: the before-image `(balance 16 ‖ paid 8)` of a block that applied payments: `0x20 ‖ height (8, BE)`. Nine bytes like
/// `journal_key`, under a different first byte, so the two can never collide (nor with 0x00-0x03).
fn payment_journal_key(height: u64) -> [u8; 9] {
    let mut k = [0x20u8; 9];
    k[1..].copy_from_slice(&height.to_be_bytes());
    k
}

/// Story 8.5: the PUBLIC RECORD of payment number `seq`: `0x30 ‖ seq (8, BE)` → `height (8) ‖ amount (8) ‖ fee (8) ‖ purpose`. This is where
/// "the Foundation is watched" is checkable (D-66 §19): what was paid, when, and the stated reason, for anyone who reads the table.
/// The recipient is not here: it is a note in the tree, whose `pk` is fresh per payment (see `FoundationPayment::pk`).
fn payment_record_key(seq: u64) -> [u8; 9] {
    let mut k = [0x30u8; 9];
    k[1..].copy_from_slice(&seq.to_be_bytes());
    k
}

/// A payment's public record, as read back (`FoundationAccount::payment_record`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentRecord {
    pub height: u64,
    pub amount: u64,
    /// The fee paid to the miner: the audit needs it, since `amount + fee` left the balance.
    pub fee: u64,
    /// The stated purpose. ⛔ It names the WORK, never a person (D-68, I-2): a documented obligation, not a validity rule.
    pub purpose: Vec<u8>,
}

/// The frozen permutation of the roster (Story 8.1), pulled in the way `k_table.bin` and the roster are.
const PERMUTATION_BYTES_EMBEDDED: &[u8] =
    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../reference/phase1-math/city_permutation.bin"));
/// `reference/phase1-math/city_permutation.bin.sha256`. The node refuses to start on any other bytes. Story 1.24 (re-derived from D-808/
/// D-809's roster bytes): it was `ec9a57ad623bd46c9b3a1da10cd6cff82ff198165e8a72230ff51c1ed1c34d48` (D-806's roster). Story 1.26 (re-derived
/// from D-843's roster bytes: the seed is the sha256 of the WHOLE roster file, so a changed amount moves it): it was
/// `3f164eccb7c368f5d46a9b846fb05db7b99c23b0b1083ebfa49de638077d8247`.
pub const PERMUTATION_SHA256: &str = "c32ff67ab0d81c19e4892259fef4c65a61f224261ac62530a57ed8c07abd30ac";

/// The embedded permutation, verified against `PERMUTATION_SHA256` before it is parsed, once per process.
pub(crate) fn frozen_permutation() -> Result<Arc<Vec<u16>>, FoundationStoreError> {
    static PERM: OnceLock<Result<Arc<Vec<u16>>, String>> = OnceLock::new();
    PERM.get_or_init(|| {
        let found = hex::encode(Sha256::digest(PERMUTATION_BYTES_EMBEDDED));
        if found != PERMUTATION_SHA256 {
            return Err(format!("the embedded city permutation hashes to {found}, not {PERMUTATION_SHA256}"));
        }
        phase1_math::permutation::permutation_from_le_bytes(PERMUTATION_BYTES_EMBEDDED)
            .map(Arc::new)
            .ok_or_else(|| "the embedded city permutation is not a permutation of the roster".to_string())
    })
    .clone()
    .map_err(FoundationStoreError::PermutationInvalid)
}

/// The most signers a set may hold: **`MAX_SIGNERS`, DEFINED in `docs/mechanisms.md` §2** (D-844: 8, it was 64, Story 1.25's DW-844). The row is
/// `8 + 64n` bytes, so this bounds it. Lowering it after genesis would be a soft fork, raising it a hard fork.
pub const MAX_SIGNERS: usize = 8;
/// The most signatures an item may CARRY (a payment, a term seal, a re-key's Foundation half): **`MAX_FOUNDATION_SIGNATURES`, DEFINED in
/// `docs/mechanisms.md` §2** (D-846: 2). A threshold above it could never be met, so no set is made with one. Counted before any signature is verified.
pub const MAX_FOUNDATION_SIGNATURES: usize = 2;
const _: () = assert!(MAX_FOUNDATION_SIGNATURES <= MAX_SIGNERS);
/// `FOUNDATION_SIGNER_THRESHOLD` at genesis (`mechanisms.md` §2): 1 of 1.
pub const GENESIS_THRESHOLD: u32 = 1;

#[derive(Debug, thiserror::Error)]
pub enum FoundationStoreError {
    #[error("a foundation signer set needs at least one signer")]
    NoSigners,
    #[error("a foundation signer set holds at most {MAX_SIGNERS} signers, not {0}")]
    TooManySigners(usize),
    #[error("the foundation threshold must be at least 1, and was 0")]
    ThresholdZero,
    #[error("the foundation threshold {threshold} exceeds its {signers} signers: no signature set could ever meet it")]
    ThresholdAboveSigners { threshold: u32, signers: usize },
    #[error("the foundation threshold {threshold} exceeds the {max} signatures an item may carry (D-846): no item could ever meet it")]
    ThresholdAboveItemCap { threshold: u32, max: usize },
    /// Story 23.5: the founder checkpoint set's twin, raised by `rekey::FounderKeySet::new`.
    #[error("the founder threshold {threshold} exceeds the {max} signature a city re-key's founder half carries (D-846): no re-key could ever meet it")]
    FounderThresholdAboveItemCap { threshold: u32, max: usize },
    #[error("foundation signer {index} is not a usable public key: {why}")]
    BadSigner { index: usize, why: &'static str },
    #[error("foundation signers {first} and {second} are the same key, or share a half of it")]
    DuplicateSigner { first: usize, second: usize },
    #[error("the foundation signer-set row is malformed: {0}")]
    Malformed(String),
    #[error("the foundation account is already written: it is written once, at genesis, and by no path afterwards")]
    AlreadyWritten,
    #[error("the store holds a foundation account that is not the genesis one ({0}): refused, never opened")]
    StoredMismatch(String),
    #[error("the store holds only one of the foundation account's two rows (signers and balance): a partial write, refused")]
    PartialWrite,
    #[error("the store holds a chain but no foundation account: a corrupt store")]
    AccountMissing,
    #[error("the frozen city permutation is not the one this build was made with: {0}")]
    PermutationInvalid(String),
    #[error("the foundation account has not been written: a boundary needs the genesis account")]
    NotWritten,
    #[error("height {0} is not an epoch boundary")]
    NotABoundary(u64),
    #[error("the boundary at height {height} was offered to an account last settled at {settled:?}: boundaries apply in order, once each")]
    OutOfOrder { height: u64, settled: Option<u64> },
    #[error("the foundation journal has no before-image for the boundary at height {0}")]
    MissingJournalRecord(u64),
    #[error("the genesis boundary cannot be undone")]
    CannotUndoGenesis,
    #[error("the foundation balance overflowed")]
    BalanceOverflow,
    #[error("the foundation payment journal has no before-image for the payments at height {0}")]
    MissingPaymentJournal(u64),
    #[error("foundation payment refused: {0}")]
    Payment(#[from] FoundationPaymentError),
    #[error("term decision refused: {0}")]
    Term(#[from] term::TermError),
    #[error(
        "this build carries the LocalNet Foundation signer (the `localnet-foundation-signer` feature, whose key is PUBLISHED and worthless) \
         and the network is {0}: refused, before any database opens. That feature is honoured on LocalNet alone"
    )]
    LocalnetSignerOffLocalnet(String),
    #[error("storage error: {0}")]
    Store(#[from] StoreError),
}

impl FoundationStoreError {
    /// `true` if this refusal is a **verdict on a block that carries the payment** (Story 8.7d, D-206): a Foundation payment's own
    /// rules (`FoundationPaymentError`), which are a function of the block and the state its parent names. `false` for the machine's:
    /// storage, a malformed row, and a payment whose note could not be hashed or whose counters overflowed.
    pub fn is_a_verdict_on_a_block(&self) -> bool {
        match self {
            FoundationStoreError::Payment(e) => !matches!(e, FoundationPaymentError::Hash(_) | FoundationPaymentError::Overflow),
            // Story 10.2: a term item's own rules are a function of the block and the state its parent names; a malformed row or an
            // overflowed counter is the machine's.
            FoundationStoreError::Term(e) => e.is_a_verdict_on_a_block(),
            _ => false,
        }
    }
}

/// The most bytes a payment's purpose may hold: **`FOUNDATION_PURPOSE_MAX_BYTES`, DEFINED in `docs/mechanisms.md` §2 and nowhere
/// else** (the single-definition rule); this is the code's copy, and `foundation_payment_the_purpose_bound_is_the_one_mechanisms_md_defines`
/// pins the two together.
pub const FOUNDATION_PURPOSE_MAX_BYTES: usize = 256;
/// The domain tag of the digest the signers sign (H-1): a Foundation payment is not an award, a cancellation or anything else.
pub const FOUNDATION_PAYMENT_DOMAIN: &[u8] = b"AGC/v1/foundation-payment";
const _: () = assert!(FOUNDATION_PAYMENT_DOMAIN.len() <= phase1_math::CHAIN_TAG_MAX_BYTES);

/// Every reason a Foundation payment is refused, each its own named reason (never a generic one).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FoundationPaymentError {
    #[error("the purpose is missing (empty, or only spaces, punctuation or invisible characters): it is mandatory, not optional")]
    PurposeMissing,
    #[error("the purpose is {len} bytes, over the bound of {max}")]
    PurposeTooLong { len: usize, max: usize },
    #[error("the purpose is not readable text (invalid UTF-8, or a control or bidi character)")]
    PurposeNotText,
    #[error("the amount {amount} is below MIN_FOUNDATION_PAYMENT ({min}): a payment smaller than 1 AGC would cost the chain a permanent row for dust")]
    BelowMinimum { amount: u64, min: u128 },
    #[error("a block carries {count} Foundation payments, over FOUNDATION_MAX_PAYMENTS_PER_BLOCK ({max})")]
    TooManyInBlock { count: usize, max: usize },
    #[error("the payment expired: its expiry_height is {expiry_height} and the block is at height {height} (at or past it is refused)")]
    Expired { expiry_height: u64, height: u64 },
    #[error("the payment's expiry_height {expiry_height} is further than FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS ahead of the block: at most {limit} is allowed at this height")]
    ExpiryTooFar { expiry_height: u64, limit: u64 },
    #[error("the recipient key is not a canonical field element")]
    RecipientNotCanonical,
    #[error("the fee {fee} is below the floor {floor} for a payment of {size} bytes")]
    FeeBelowFloor { fee: u64, floor: u128, size: usize },
    #[error("the payment's sequence number is {got} but the account expects {expected}: a replay, a skip or a duplicate")]
    WrongSequence { expected: u64, got: u64 },
    #[error("signer index {index} is not one of the {signers} signers")]
    SignerIndexOutOfRange { index: u32, signers: usize },
    #[error("the signer indices are not strictly increasing (index {index} after {previous})")]
    SignerIndicesNotIncreasing { previous: u32, index: u32 },
    #[error("the signature of signer {index} does not verify under that signer's key")]
    BadSignature { index: u32 },
    #[error("{have} valid signatures, the threshold is {need}")]
    ThresholdNotMet { have: usize, need: u32 },
    #[error("{have} signatures, an item carries at most {max} (D-846)")]
    TooManySignatures { have: usize, max: usize },
    #[error("the payment of {needed} (amount plus fee) exceeds the balance {balance}")]
    ExceedsBalance { needed: u128, balance: u128 },
    #[error("the Foundation's counters overflowed")]
    Overflow,
    #[error("hashing the note: {0}")]
    Hash(String),
}

/// **One payment out of the Foundation's public balance to a person, with a stated purpose** (Story 8.5, `mechanisms.md` §6.6;
/// D-66 §§14, 19). The recipient is `(pk, tag_field)` exactly as a coinbase output is: the chain DERIVES the note commitment from
/// the public `amount` ([`derive_foundation_note`]), never taking one from the sender.
///
/// ⛔ **THE PURPOSE DESCRIBES THE WORK, NEVER THE PERSON** (D-68, I-2). AGC has no identity layer, anywhere, and must never acquire
/// one. The purpose is public, mandatory and written by the director, so "paid <name> for the Lagos translation" would put a name
/// in consensus state, forever: an identity layer by the back door. Write *what was done* ("Lagos translation of the wallet guide"),
/// never *who did it*. ⚠️ Consensus cannot enforce prose: this is a **documented obligation on the director**, not a validity rule,
/// and no test covers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundationPayment {
    /// Must equal the account's `paid` counter (replay protection that survives a reorg).
    pub seq: u64,
    /// The public amount of the recipient's note.
    pub amount: u64,
    /// The recipient's note key. ⚠️ `pk`, `amount` and `r = H(TAG_FOUNDATION_NOTE, seq)` are all public, so the note is linkable
    /// to `pk`, and to a person if `pk` is their address's. Its later spend is linkable too (corrected by Story 22.6,
    /// 2026-11-28; D-204 P-4): the nullifier needs `sk`, but a spend at age >= 1 publishes `(owed, age)`, which matches this
    /// public `amount` and `stamp`; a spend at age 0 that sends it on alone only delays that by one payment (finding
    /// L2 of the AGC-17 report).
    /// So the recipient MUST give a FRESH `pk` for every payment, never a reusable one, exactly as a miner should for a
    /// coinbase (D-54's output side). Guidance, not consensus; a fresh `pk` does not stop the join to the later spend.
    /// The stock wallet has no command for making such a key yet; how it is made and its note spent is Story 22.12's.
    pub pk: Field,
    pub tag_field: [u8; TAG_FIELD_LEN],
    /// ⛔ The stated purpose: mandatory, UTF-8, at most [`FOUNDATION_PURPOSE_MAX_BYTES`], counted in the fee. **It names the WORK,
    /// never a person (D-68, I-2); see the type's documentation.**
    pub purpose: Vec<u8>,
    /// Joins the block's fees, so it reaches the miner like any fee.
    pub fee: u64,
    /// ⛔ **Story 12.9 (D-213 §3 item 5):** the payment is refused in any block whose height is AT OR PAST this (`Expired`), so two
    /// signatures for one `seq` cannot both stay mineable forever. Inside the signed digest; 8 bytes on the wire.
    pub expiry_height: u64,
    /// `(signer index, hybrid signature)`, indices strictly increasing, at most [`MAX_FOUNDATION_SIGNATURES`].
    pub signatures: Vec<(u32, FoundationSignature)>,
}

// The two purpose predicates are explicit code-point lists, never `char::is_alphanumeric` / `is_control`: those read the standard
// library's Unicode tables, which change with the toolchain, so a toolchain upgrade would silently change which payments are valid
// (a fork). These lists are `mechanisms.md` §6.6 item 6, frozen at genesis.

/// Not text a watcher can read (`PurposeNotText`): the C0 and C1 controls and DEL, the Unicode line and paragraph separators
/// (a line break, refused like LF), the bidi controls, and the interlinear annotation controls (which hide text).
fn purpose_char_is_not_text(c: char) -> bool {
    matches!(
        c,
        '\u{0000}'..='\u{001F}'
            | '\u{007F}'..='\u{009F}'
            | '\u{061C}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FFF9}'..='\u{FFFB}'
    )
}

/// States nothing (`PurposeMissing` if EVERY character is one): ASCII space and punctuation, the Unicode spaces, the blank
/// Braille pattern, and the invisible joiners, fillers, selectors, format controls and tag characters. Every other character
/// (an ASCII letter or digit, any other script) states something.
fn purpose_char_is_blank(c: char) -> bool {
    (c.is_ascii() && !c.is_ascii_alphanumeric())
        || matches!(
            c,
            '\u{00A0}'
                | '\u{00AD}'
                | '\u{034F}'
                | '\u{115F}'
                | '\u{1160}'
                | '\u{1680}'
                | '\u{17B4}'
                | '\u{17B5}'
                | '\u{180B}'..='\u{180F}'
                | '\u{2000}'..='\u{200D}'
                | '\u{202F}'
                | '\u{205F}'..='\u{2064}'
                | '\u{2800}'
                | '\u{3000}'
                | '\u{3164}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{1D173}'..='\u{1D17A}'
                | '\u{E0000}'..='\u{E007F}'
                | '\u{E0100}'..='\u{E01EF}'
        )
}

impl FoundationPayment {
    /// The bytes this payment counts for in the fee: the fixed fields, the purpose and each signature (`4 + 7,920`,
    /// [`FOUNDATION_SIGNATURE_WIRE_BYTES`]), so a longer purpose or more signatures cost more (I-10).
    pub fn wire_size(&self) -> usize {
        // seq 8 + amount 8 + pk 32 + tag + purpose_len 2 + fee 8 + expiry_height 8 + signature count 2
        68 + TAG_FIELD_LEN + self.purpose.len() + FOUNDATION_SIGNATURE_WIRE_BYTES * self.signatures.len()
    }

    /// `FEE_PRICE_PER_BYTE x wire_size` (D-25).
    pub fn fee_floor(&self) -> u128 {
        phase1_math::FEE_PRICE_PER_BYTE * self.wire_size() as u128
    }

    /// The digest the signers sign: SHA-256 of the chain prefix `P(FOUNDATION_PAYMENT_DOMAIN)` (D-212: `genesis` is the AGC genesis
    /// hash of the chain it is signed for, hashed once per process) and EVERY field (but the signatures). ⛔ Nothing here is sent, so
    /// the payment's `wire_size()` and fee are what they were.
    pub fn digest(&self, genesis: &[u8; 32]) -> [u8; 32] {
        let mut h = super::chain_binding::prefixed_hasher(FOUNDATION_PAYMENT_DOMAIN, genesis);
        h.update(self.seq.to_be_bytes());
        h.update(self.amount.to_be_bytes());
        h.update(self.pk);
        h.update(self.tag_field);
        h.update(u16::try_from(self.purpose.len()).unwrap_or(u16::MAX).to_be_bytes());
        h.update(&self.purpose);
        h.update(self.fee.to_be_bytes());
        h.update(self.expiry_height.to_be_bytes());
        h.finalize().into()
    }

    /// The checks that need no account: purpose, the floor, recipient, fee floor.
    pub(crate) fn check_form(&self) -> Result<(), FoundationPaymentError> {
        if self.purpose.len() > FOUNDATION_PURPOSE_MAX_BYTES {
            return Err(FoundationPaymentError::PurposeTooLong { len: self.purpose.len(), max: FOUNDATION_PURPOSE_MAX_BYTES });
        }
        let text = std::str::from_utf8(&self.purpose).map_err(|_| FoundationPaymentError::PurposeNotText)?;
        // Control characters (NUL, newlines, escapes) and bidi controls (which make a watcher read the text in another order) are
        // not text a watcher can read: refused as not text.
        if text.chars().any(purpose_char_is_not_text) {
            return Err(FoundationPaymentError::PurposeNotText);
        }
        // Empty, blank, invisible or ASCII-punctuation-only: nothing that states a purpose. (That it names the work and not a person
        // is the director's obligation, never a validity rule.)
        if text.chars().all(purpose_char_is_blank) {
            return Err(FoundationPaymentError::PurposeMissing);
        }
        // Story 8.7d (D-206): the floor is `MIN_FOUNDATION_PAYMENT` (1 AGC, `mechanisms.md` §2), which replaces the old "not zero".
        if u128::from(self.amount) < phase1_math::MIN_FOUNDATION_PAYMENT {
            return Err(FoundationPaymentError::BelowMinimum {
                amount: self.amount,
                min: phase1_math::MIN_FOUNDATION_PAYMENT,
            });
        }
        if !is_canonical_field(&self.pk) {
            return Err(FoundationPaymentError::RecipientNotCanonical);
        }
        let floor = self.fee_floor();
        if u128::from(self.fee) < floor {
            return Err(FoundationPaymentError::FeeBelowFloor { fee: self.fee, floor, size: self.wire_size() });
        }
        Ok(())
    }

    /// The signature rule against `set`: strictly increasing in-range indices, every signature valid, at least `threshold`.
    fn check_signatures(&self, set: &FoundationSignerSet, genesis: &[u8; 32]) -> Result<(), FoundationPaymentError> {
        check_signature_set(set, &self.digest(genesis), &self.signatures)
    }

    /// **Story 16.7: signs this payment as signer `index` of a set, with the hybrid secrets `secret` (Story 23.4), over
    /// [`digest`](Self::digest) and no other bytes.** The signature replaces any earlier one at that index (or is inserted at it) and the list
    /// stays sorted by index, which is the order [`check_signature_set`] demands. ⛔ The fee is inside the digest, so it must be final BEFORE
    /// the first signature: a payment of an m-of-n set carries `threshold` signatures (`wire_size` counts each), so its fee floor is that of a
    /// payment with that many. Whether the key is the set's key at `index` is for [`verify_signatures`](Self::verify_signatures) to say: this
    /// signs, it does not judge.
    pub fn sign_as(&mut self, genesis: &[u8; 32], index: u32, secret: &HybridSecret) {
        let signature = secret.sign(&self.digest(genesis));
        put_signature(&mut self.signatures, index, signature);
    }

    /// **Story 16.7: the node's own signature rule, judged against `set` for the chain `genesis`** (at most
    /// [`MAX_FOUNDATION_SIGNATURES`], indices strictly increasing and in range, every signature valid, at least the threshold): the very
    /// function the account calls ([`check_signature_set`]).
    pub fn verify_signatures(&self, set: &FoundationSignerSet, genesis: &[u8; 32]) -> Result<(), FoundationPaymentError> {
        self.check_signatures(set, genesis)
    }
}

/// Puts a signature into a list kept sorted by signer index, replacing the one at that index.
pub(super) fn put_signature<S>(list: &mut Vec<(u32, S)>, index: u32, signature: S) {
    match list.binary_search_by_key(&index, |(i, _)| *i) {
        Ok(at) => list[at] = (index, signature),
        Err(at) => list.insert(at, (index, signature)),
    }
}

/// **The ONE statement of the Foundation's signature rule** (a payment's, since Story 10.2 a term seal's, and a re-key's Foundation half):
/// at most [`MAX_FOUNDATION_SIGNATURES`], the indices strictly increasing and in range, every hybrid signature valid under that signer's key
/// over `digest` (`HybridStrict`: BOTH halves), and at least `set.threshold` of them. Any invalid one rejects the whole set.
///
/// ⭐ **Story 23.4 (DW-1572): every entry's Ed25519 half is checked before any SLH-DSA half is computed** ([`check_cheap_halves`], then
/// [`CheapHalvesPassed::check_slh_dsa_halves`]), so a junk entry beside a valid one costs Ed25519 checks only.
pub(crate) fn check_signature_set(
    set: &FoundationSignerSet,
    digest: &[u8; 32],
    signatures: &[(u32, FoundationSignature)],
) -> Result<(), FoundationPaymentError> {
    check_cheap_halves(set, digest, signatures)?.check_slh_dsa_halves()
}

/// A signature list whose every cheap rule passed and whose SLH-DSA halves are still to be checked. It is made by [`check_cheap_halves`]
/// alone, so no path can reach an SLH-DSA verification of this list before every Ed25519 half passed.
#[must_use = "the SLH-DSA halves are not checked until check_slh_dsa_halves runs"]
pub(crate) struct CheapHalvesPassed<'a> {
    set: &'a FoundationSignerSet,
    digest: [u8; 32],
    signatures: &'a [(u32, FoundationSignature)],
}

/// The first pass of [`check_signature_set`], which costs no SLH-DSA: the count, then per entry the index order, the range and the Ed25519
/// half, then the threshold. A signature this process already verified in full (`authority_sig`'s memory) is not checked again.
pub(crate) fn check_cheap_halves<'a>(
    set: &'a FoundationSignerSet,
    digest: &[u8; 32],
    signatures: &'a [(u32, FoundationSignature)],
) -> Result<CheapHalvesPassed<'a>, FoundationPaymentError> {
    if signatures.len() > MAX_FOUNDATION_SIGNATURES {
        return Err(FoundationPaymentError::TooManySignatures { have: signatures.len(), max: MAX_FOUNDATION_SIGNATURES });
    }
    let mut previous: Option<u32> = None;
    for (index, sig) in signatures {
        if let Some(p) = previous.filter(|p| *p >= *index) {
            return Err(FoundationPaymentError::SignerIndicesNotIncreasing { previous: p, index: *index });
        }
        previous = Some(*index);
        let key = set.key_at(*index)?;
        if authority_sig::is_remembered(key, digest, sig) {
            continue;
        }
        #[cfg(test)]
        count_signature_verify();
        if !authority_sig::ed25519_half_verifies(key, digest, sig) {
            return Err(FoundationPaymentError::BadSignature { index: *index });
        }
    }
    if signatures.len() < usize::try_from(set.threshold).unwrap_or(usize::MAX) {
        return Err(FoundationPaymentError::ThresholdNotMet { have: signatures.len(), need: set.threshold });
    }
    Ok(CheapHalvesPassed { set, digest: *digest, signatures })
}

impl CheapHalvesPassed<'_> {
    /// The second pass: each signature in full, through the one hybrid verifier and its memory of passes.
    pub(crate) fn check_slh_dsa_halves(self) -> Result<(), FoundationPaymentError> {
        for (index, sig) in self.signatures {
            if !authority_sig::verify_remembered(self.set.key_at(*index)?, &self.digest, sig) {
                return Err(FoundationPaymentError::BadSignature { index: *index });
            }
        }
        Ok(())
    }
}

/// **The checks on a block's Foundation payments that are a function of the list alone** (Story 8.7d, D-206): at most
/// `FOUNDATION_MAX_PAYMENTS_PER_BLOCK` (counted before anything else, so a long list costs nothing), then each payment's form
/// (purpose, `MIN_FOUNDATION_PAYMENT`, recipient, fee floor). No account, no signature: a reorg runs it BEFORE its rewind
/// (`authenticate_branch`) and `plan_block` runs the very same function.
pub fn check_block_form(payments: &[FoundationPayment]) -> Result<(), FoundationPaymentError> {
    if payments.len() > phase1_math::FOUNDATION_MAX_PAYMENTS_PER_BLOCK {
        return Err(FoundationPaymentError::TooManyInBlock {
            count: payments.len(),
            max: phase1_math::FOUNDATION_MAX_PAYMENTS_PER_BLOCK,
        });
    }
    payments.iter().try_for_each(FoundationPayment::check_form)
}

/// What a batch of payments does to the account, computed without writing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaymentsOutcome {
    pub balance_after: u128,
    pub paid_after: u64,
    /// Sum of the fees: it joins the block's fees.
    pub total_fee: u128,
}

/// The note a payment creates, derived from its public fields only (so the amount cannot lie): `commitment = H(TAG_NOTE, pk,
/// amount, r, stamp)` with `r = H(TAG_FOUNDATION_NOTE, seq)` and `stamp = epoch_at_height_in(height, blocks_per_epoch)` (demurrage ages it from the
/// payment's epoch). The same note hash as a coinbase's (`derive_coinbase_note`), the same `Poseidon2` handle: not a second format.
pub fn derive_foundation_note(
    hasher: &mut Poseidon2,
    payment: &FoundationPayment,
    height: u64,
    blocks_per_epoch: u64,
) -> Result<crate::blocks::agc_block::NoteLeaf, FoundationPaymentError> {
    foundation_note_opening(hasher, payment, height, blocks_per_epoch).map(|o| o.leaf())
}

/// [`derive_foundation_note`] with the whole opening (Story 9.2). The ONE derivation: the leaf above is this opening's leaf.
pub fn foundation_note_opening(
    hasher: &mut Poseidon2,
    payment: &FoundationPayment,
    height: u64,
    blocks_per_epoch: u64,
) -> Result<crate::blocks::agc_block::PublicOpening, FoundationPaymentError> {
    let hash_err = |e: poseidon2::Poseidon2Error| FoundationPaymentError::Hash(e.to_string());
    let r = hasher
        .sponge(&[poseidon2::tag(poseidon2::TAG_FOUNDATION_NOTE_ASCII), poseidon2::from_u64(payment.seq)])
        .map_err(hash_err)?;
    let stamp = phase1_math::epoch_at_height_in(height, blocks_per_epoch);
    let commitment = hasher
        .sponge(&[
            poseidon2::tag(poseidon2::TAG_NOTE_ASCII),
            payment.pk,
            poseidon2::from_u64(payment.amount),
            r,
            poseidon2::from_u64(u64::from(stamp)),
        ])
        .map_err(hash_err)?;
    Ok(crate::blocks::agc_block::PublicOpening {
        pk: payment.pk,
        amount: payment.amount,
        r,
        stamp,
        commitment,
        tag_field: payment.tag_field,
    })
}

#[cfg(test)]
thread_local! {
    /// **Tests only (Story 16.24):** how many signatures [`check_signature_set`] (and a re-key's founder rule) checked on this thread: a re-key's form
    /// row claims "zero signature verifications", and the test counts them rather than inferring it from an error. Story 23.4: a signature the memory of
    /// passes already holds is not counted, and the two passes over one signature count once.
    static SIGNATURE_VERIFY_CALLS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Tests only: counts one signature checked (see [`signature_verify_calls`]).
#[cfg(test)]
pub(super) fn count_signature_verify() {
    SIGNATURE_VERIFY_CALLS.with(|c| c.set(c.get() + 1));
}

/// Tests only: signatures verified by [`check_signature_set`] on this thread so far.
#[cfg(test)]
pub(crate) fn signature_verify_calls() -> u64 {
    SIGNATURE_VERIFY_CALLS.with(|c| c.get())
}

#[cfg(test)]
thread_local! {
    /// Tests only: a signer set standing in for the genesis one (the placeholder key has no known secret, so no test could sign).
    static GENESIS_SET_OVERRIDE: std::cell::RefCell<Option<FoundationSignerSet>> = const { std::cell::RefCell::new(None) };
}

/// Tests only: while alive, `FoundationSignerSet::genesis()` on this thread is `set`, so a state, its reopens and its reloads all
/// agree on a set the test can sign for. It never touches a genesis row.
#[cfg(test)]
pub(crate) struct TestSignerSetGuard {
    previous: Option<FoundationSignerSet>,
}

#[cfg(test)]
impl TestSignerSetGuard {
    pub(crate) fn install(set: FoundationSignerSet) -> Self {
        let previous = GENESIS_SET_OVERRIDE.with(|s| s.borrow_mut().replace(set));
        TestSignerSetGuard { previous }
    }
}

#[cfg(test)]
impl Drop for TestSignerSetGuard {
    fn drop(&mut self) {
        GENESIS_SET_OVERRIDE.with(|s| *s.borrow_mut() = self.previous.take());
    }
}

/// `{signers, threshold}`: validated at construction, so a set that exists is one a genesis may carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundationSignerSet {
    signers: Vec<SignerKey>,
    threshold: u32,
}

impl FoundationSignerSet {
    /// ⛔ Rejects `threshold == 0`, `threshold > signers`, `threshold > MAX_FOUNDATION_SIGNATURES` (Story 23.4, D-846), no signers, more
    /// than [`MAX_SIGNERS`], an unusable key (`usable_hybrid_key`) and a HALF used twice. m-of-n is accepted.
    pub fn new(signers: Vec<SignerKey>, threshold: u32) -> Result<Self, FoundationStoreError> {
        if signers.is_empty() {
            return Err(FoundationStoreError::NoSigners);
        }
        if signers.len() > MAX_SIGNERS {
            return Err(FoundationStoreError::TooManySigners(signers.len()));
        }
        if threshold == 0 {
            return Err(FoundationStoreError::ThresholdZero);
        }
        if usize::try_from(threshold).map_or(true, |t| t > signers.len()) {
            return Err(FoundationStoreError::ThresholdAboveSigners { threshold, signers: signers.len() });
        }
        if usize::try_from(threshold).map_or(true, |t| t > MAX_FOUNDATION_SIGNATURES) {
            return Err(FoundationStoreError::ThresholdAboveItemCap { threshold, max: MAX_FOUNDATION_SIGNATURES });
        }
        for (index, key) in signers.iter().enumerate() {
            usable_hybrid_key(key).map_err(|why| FoundationStoreError::BadSigner { index, why })?;
            // "Never re-used" is per half (D-844): neither half of this key may be either half of an earlier one.
            let (ed, slh) = key_halves(key);
            let shares = |other: &SignerKey| {
                let (e, s) = key_halves(other);
                ed == e || ed == s || slh == e || slh == s
            };
            if let Some(first) = signers[..index].iter().position(shares) {
                return Err(FoundationStoreError::DuplicateSigner { first, second: index });
            }
        }
        Ok(FoundationSignerSet { signers, threshold })
    }

    /// The key a signature's index names.
    fn key_at(&self, index: u32) -> Result<&SignerKey, FoundationPaymentError> {
        usize::try_from(index)
            .ok()
            .and_then(|i| self.signers.get(i))
            .ok_or(FoundationPaymentError::SignerIndexOutOfRange { index, signers: self.signers.len() })
    }

    /// Every 32-byte half of every signer's key: what a city key, or the founder key, may never be (D-844: per half).
    pub fn halves(&self) -> impl Iterator<Item = [u8; HYBRID_ED25519_KEY_BYTES]> + '_ {
        self.signers.iter().flat_map(|k| {
            let (ed, slh) = key_halves(k);
            [*ed, *slh]
        })
    }

    /// The genesis set on LocalNet: [`genesis_for`](Self::genesis_for) with `Network::LocalNet`, which cannot fail.
    pub fn genesis() -> Self {
        Self::genesis_for(Network::LocalNet).expect("LocalNet's genesis signer set is always available")
    }

    /// **The genesis set for `network`** (Story 8.7d, D-206): the placeholder key at 1-of-1, whose private half nobody knows.
    ///
    /// ⛔ **The one exception** is a build with the `localnet-foundation-signer` Cargo feature, which is off in every release profile:
    /// on LocalNet alone its genesis signer is a 1-of-1 key whose seed is PUBLISHED and worthless
    /// (`localnet_signer::LOCALNET_SIGNER_SEED`), so the ten-node legs can run a real payment. Under the feature on ANY OTHER
    /// network this refuses ([`FoundationStoreError::LocalnetSignerOffLocalnet`]); the node calls
    /// [`check_signer_feature_network`] before it opens a database, so it never gets as far as a genesis. The `failpoints`
    /// feature (D-115) is the precedent: honoured on LocalNet alone.
    pub fn genesis_for(network: Network) -> Result<Self, FoundationStoreError> {
        #[cfg(test)]
        if let Some(set) = GENESIS_SET_OVERRIDE.with(|s| s.borrow().clone()) {
            return Ok(set);
        }
        check_signer_feature_network(network)?;
        // Story 16.7: with `localnet-foundation-multisig` the LocalNet test set is 2-of-3 over three published, worthless keys (a build-time device,
        // like the 1-of-1 one: LocalNet's manifest line stays the placeholder, so its `G` is the same with or without the feature).
        #[cfg(feature = "localnet-foundation-multisig")]
        {
            FoundationSignerSet::new(localnet_signer::multisig_public_keys(), localnet_signer::MULTISIG_THRESHOLD)
        }
        #[cfg(all(feature = "localnet-foundation-signer", not(feature = "localnet-foundation-multisig")))]
        {
            FoundationSignerSet::new(vec![localnet_signer::public_key()], GENESIS_THRESHOLD)
        }
        #[cfg(not(feature = "localnet-foundation-signer"))]
        {
            FoundationSignerSet::new(vec![genesis_signer_key(network)], GENESIS_THRESHOLD)
        }
    }

    pub fn signers(&self) -> &[SignerKey] {
        &self.signers
    }

    pub fn threshold(&self) -> u32 {
        self.threshold
    }

    /// `threshold (4, BE) ‖ count (4, BE) ‖ count × 64-byte hybrid key`.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + HYBRID_KEY_BYTES * self.signers.len());
        out.extend_from_slice(&self.threshold.to_be_bytes());
        out.extend_from_slice(&u32::try_from(self.signers.len()).expect("bounded by MAX_SIGNERS").to_be_bytes());
        for key in &self.signers {
            out.extend_from_slice(key);
        }
        out
    }

    /// The inverse of [`encode`](Self::encode), exact: any other length, and any set `new` would refuse, is an error.
    pub fn parse(bytes: &[u8]) -> Result<Self, FoundationStoreError> {
        if bytes.len() < 8 {
            return Err(FoundationStoreError::Malformed(format!("{} bytes, fewer than the 8-byte header", bytes.len())));
        }
        let threshold = u32::from_be_bytes(bytes[..4].try_into().expect("4 bytes"));
        let count = u32::from_be_bytes(bytes[4..8].try_into().expect("4 bytes"));
        let count = usize::try_from(count).unwrap_or(usize::MAX);
        if count > MAX_SIGNERS || bytes.len() != 8 + HYBRID_KEY_BYTES * count {
            return Err(FoundationStoreError::Malformed(format!(
                "{} bytes do not hold the {count} signers the header claims",
                bytes.len()
            )));
        }
        let signers = bytes[8..].chunks_exact(HYBRID_KEY_BYTES).map(|c| SignerKey::try_from(c).expect("64 bytes")).collect();
        FoundationSignerSet::new(signers, threshold)
    }
}

/// **Refuses a build that carries the LocalNet Foundation signer on any network but LocalNet** (Story 8.7d, D-206). Without the
/// `localnet-foundation-signer` feature (every release build) it is always `Ok`. The node calls it first thing at start-up, before
/// a database is opened or created, so a feature build pointed at TestNet or MainNet stops there.
pub fn check_signer_feature_network(network: Network) -> Result<(), FoundationStoreError> {
    #[cfg(feature = "localnet-foundation-signer")]
    if network != Network::LocalNet {
        return Err(FoundationStoreError::LocalnetSignerOffLocalnet(format!("{network:?}")));
    }
    #[cfg(not(feature = "localnet-foundation-signer"))]
    let _ = network;
    Ok(())
}

/// **The Ed25519 half of the Foundation's genesis signer on MainNet** (DW-500, D-210): the raw 32-byte Ed25519 point (RFC 8032) of
/// `Public_keys/Mainnet_Keys/id_ed25519_foundationKey.pub` (OpenSSH fingerprint `SHA256:E4O8ir9+D3hBT3J10Zr+ZBxQ3oIGr6MSmr2PoVJKvtI`), supplied by
/// the founder as director for the lean MVP. 1-of-1 (`GENESIS_THRESHOLD`). A key is a consensus constant: it is part of the genesis state, so
/// changing it after any genesis exists is a hard fork. `foundation_genesis_signer_is_the_key_in_public_keys` pins the bytes to the file.
pub const FOUNDATION_GENESIS_SIGNER_KEY: [u8; HYBRID_ED25519_KEY_BYTES] = [
    0x4b, 0x68, 0x67, 0x3b, 0x93, 0xde, 0x2c, 0x67, 0x70, 0x37, 0x35, 0x5f, 0x52, 0xf9, 0x69, 0x2c, 0xe1, 0x8a, 0xc6, 0x22, 0xed, 0x7f,
    0x6c, 0x87, 0xfe, 0x7a, 0xc2, 0x8d, 0xd4, 0x0b, 0x94, 0xcd,
];

/// **The Ed25519 half of the Foundation's genesis signer on TestNet** (D-212 §4, the founder, 2026-10-22): the raw point of
/// `Public_keys/Testnet_Keys/testnet_foundation_key.pub` (OpenSSH fingerprint `SHA256:yZVwWnoXmJw6Hjsx7KZSxtSxZq2110CGCIei8z5CiGc`), 1-of-1.
/// ⛔ Not the founder's real key and not MainNet's: key separation keeps the real key out of everyday TestNet signing. A genesis input (free
/// before genesis, a hard fork after). `foundation_genesis_signer_testnet_is_the_key_in_public_keys` pins the bytes to the file.
pub const FOUNDATION_GENESIS_SIGNER_KEY_TESTNET: [u8; HYBRID_ED25519_KEY_BYTES] = [
    0x47, 0x91, 0x4a, 0xae, 0x7d, 0x63, 0x62, 0xd7, 0xe2, 0x3d, 0x5e, 0x61, 0x15, 0xb2, 0x6e, 0x25, 0x85, 0xb2, 0x85, 0x9d, 0x48, 0x57,
    0xff, 0x54, 0xbe, 0x71, 0x3c, 0x0a, 0x6a, 0xdf, 0x3f, 0xcc,
];

/// The label of the placeholder SLH-DSA half of every network's genesis signer.
const PLACEHOLDER_SLH_LABEL: &[u8] = b"AGC/v1/placeholder-foundation-slh";

/// **The placeholder SLH-DSA half of `network`'s genesis signer** (D-844 item 8): `SHA-256("AGC/v1/placeholder-foundation-slh" ‖ network
/// byte)`. A public hash used as a public key: finding a secret for it is a preimage search, so **nobody can sign with it** until Story 23.8
/// replaces it with a real key's half.
pub fn placeholder_slh_half(network: Network) -> [u8; 32] {
    Sha256::new().chain_update(PLACEHOLDER_SLH_LABEL).chain_update([network.as_byte()]).finalize().into()
}

/// **The hybrid genesis signer of `network`** (with no LocalNet signer feature): the Ed25519 half is MainNet's or TestNet's key, or
/// `placeholder_signer` elsewhere; the SLH-DSA half is [`placeholder_slh_half`] on every network.
pub fn genesis_signer_key(network: Network) -> SignerKey {
    let ed = match network {
        Network::MainNet => FOUNDATION_GENESIS_SIGNER_KEY,
        Network::TestNet => FOUNDATION_GENESIS_SIGNER_KEY_TESTNET,
        _ => placeholder_signer(),
    };
    let mut key = [0u8; HYBRID_KEY_BYTES];
    key[..HYBRID_ED25519_KEY_BYTES].copy_from_slice(&ed);
    key[HYBRID_ED25519_KEY_BYTES..].copy_from_slice(&placeholder_slh_half(network));
    key
}

/// The genesis signer's Ed25519 half off MainNet and TestNet: `Sha256(domain ‖ counter)` tried as a compressed point, multiplied by the cofactor, first that is not of
/// small order. Hash-to-point: no secret scalar was ever chosen, so nobody can sign for it.
// With the LocalNet signer feature on, the genesis set is the published key and this is used only by tests.
pub(crate) fn placeholder_signer() -> [u8; HYBRID_ED25519_KEY_BYTES] {
    for counter in 0u8..=255 {
        let mut h = Sha256::new();
        h.update(b"AGC foundation placeholder signer v1");
        h.update([counter]);
        let candidate: [u8; 32] = h.finalize().into();
        if let Some(point) = CompressedEdwardsY(candidate).decompress() {
            let point = point.mul_by_cofactor();
            if !point.is_small_order() {
                return point.compress().to_bytes();
            }
        }
    }
    unreachable!("about half of all hashes decompress to a point")
}

/// The Foundation account over one store.
pub struct FoundationAccount {
    store: Box<dyn KvStore>,
    /// `None` until the genesis writes it (a store holding no chain).
    written: Option<Written>,
    perm: Arc<Vec<u16>>,
    /// The network this account belongs to: it decides the genesis signer set (`FoundationSignerSet::genesis_for`).
    network: Network,
    /// Blocks in an epoch on this account's network (Story 8.7a, D-89 §2): `ConsensusConstants::agc_blocks_per_epoch`, handed in by
    /// the node. Mainnet's is `phase1_math::BLOCKS_PER_EPOCH`. Every boundary test below reads this, never the model's constant.
    blocks_per_epoch: u64,
    /// **D-212: this chain's AGC genesis hash `G`**, the one every payment's digest is bound to (`FoundationPayment::digest`). Taken from
    /// the network the account opens for, so it cannot be forgotten; a payment signed for another chain is `BadSignature` here.
    genesis: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Written {
    balance: u128,
    signers: Arc<FoundationSignerSet>,
    /// The height of the last boundary applied (`None` until the genesis boundary).
    settled: Option<u64>,
    /// Story 8.5: payments made so far = the next `seq` = the number of Foundation notes in the tree.
    paid: u64,
}

impl FoundationAccount {
    /// Opens over the one store, refusing anything but the genesis account: the signers and balance rows both or neither (the
    /// settled pointer is optional only while the balance is zero, i.e. before the genesis boundary; a pointer, when present, is a
    /// multiple of the epoch length), and the signer set equal to the genesis set. The balance is whatever the boundaries have made it (Story 8.4); `check_aligned` is what holds it to the chain.
    ///
    /// An account on an epoch of `phase1_math::BLOCKS_PER_EPOCH` blocks: **mainnet's**. The node opens through
    /// [`from_store_for_epoch`](Self::from_store_for_epoch) with its network's length; this is the mainnet-shaped form tests use,
    /// and it is compiled ONLY for them, so no live caller can open an account on mainnet's length by omission.
    #[cfg(any(test, feature = "fault-injection"))]
    pub fn from_store(store: Box<dyn KvStore>) -> Result<Self, FoundationStoreError> {
        Self::from_store_for_epoch(store, Network::LocalNet, phase1_math::BLOCKS_PER_EPOCH)
    }

    /// [`from_store`](Self::from_store) for an epoch of `blocks_per_epoch` blocks (Story 8.7a): the network's
    /// `ConsensusConstants::agc_blocks_per_epoch`.
    pub fn from_store_for_epoch(
        store: Box<dyn KvStore>,
        network: Network,
        blocks_per_epoch: u64,
    ) -> Result<Self, FoundationStoreError> {
        Self::load_for_epoch(store, &FoundationSignerSet::genesis_for(network)?, network, blocks_per_epoch)
    }

    #[cfg(test)]
    fn load(store: Box<dyn KvStore>, expected: &FoundationSignerSet) -> Result<Self, FoundationStoreError> {
        Self::load_for_epoch(store, expected, Network::LocalNet, phase1_math::BLOCKS_PER_EPOCH)
    }

    fn load_for_epoch(
        store: Box<dyn KvStore>,
        expected: &FoundationSignerSet,
        network: Network,
        blocks_per_epoch: u64,
    ) -> Result<Self, FoundationStoreError> {
        let genesis = crate::blocks::genesis_block::agc_genesis_id(network);
        Self::load_for_chain(store, expected, network, blocks_per_epoch, genesis)
    }

    /// [`from_store_for_epoch`](Self::from_store_for_epoch) with the signer set and the chain's genesis hash given (Story 26.10: the
    /// genesis manifest's scripted chain has its own of both, and may not ask for the real genesis hash).
    pub(crate) fn load_for_chain(
        store: Box<dyn KvStore>,
        expected: &FoundationSignerSet,
        network: Network,
        blocks_per_epoch: u64,
        genesis: [u8; 32],
    ) -> Result<Self, FoundationStoreError> {
        assert!(blocks_per_epoch > 0, "an epoch of 0 blocks");
        let written = match (store.get(&SIGNERS_KEY)?, store.get(&BALANCE_KEY)?) {
            (None, None) => None,
            (Some(signers), Some(balance)) => {
                let set = FoundationSignerSet::parse(&signers)?;
                if &set != expected {
                    return Err(FoundationStoreError::StoredMismatch("its signer set differs from the genesis set".into()));
                }
                let balance: [u8; 16] = balance
                    .try_into()
                    .map_err(|_| FoundationStoreError::Malformed("the balance row was not 16 bytes".into()))?;
                let balance = u128::from_be_bytes(balance);
                let settled = match store.get(&SETTLED_KEY)? {
                    None => None,
                    Some(b) => Some(u64::from_be_bytes(
                        b.try_into().map_err(|_| FoundationStoreError::Malformed("the settled row was not 8 bytes".into()))?,
                    )),
                };
                match settled {
                    None if balance != 0 => {
                        return Err(FoundationStoreError::StoredMismatch(format!(
                            "its balance is {balance} but no boundary was ever settled (the settled pointer is absent)"
                        )))
                    },
                    Some(h) if h % blocks_per_epoch != 0 => return Err(FoundationStoreError::NotABoundary(h)),
                    _ => {},
                }
                let paid = match store.get(&PAID_KEY)? {
                    None => 0,
                    Some(b) => u64::from_be_bytes(
                        b.try_into().map_err(|_| FoundationStoreError::Malformed("the paid row was not 8 bytes".into()))?,
                    ),
                };
                Some(Written { balance, signers: Arc::new(set), settled, paid })
            },
            _ => return Err(FoundationStoreError::PartialWrite),
        };
        Ok(FoundationAccount {
            store,
            written,
            perm: frozen_permutation()?,
            network,
            blocks_per_epoch,
            genesis,
        })
    }

    /// **Tests only**: a fresh engine over an in-memory store.
    #[cfg(test)]
    pub fn in_memory() -> Self {
        Self::from_store(Box::new(MemKvStore::new())).expect("a fresh in-memory store holds nothing to refuse")
    }

    #[cfg(any(test, feature = "fault-injection"))]
    pub fn from_lmdb_env(env: &ChainStateLmdb) -> Result<Self, FoundationStoreError> {
        Self::from_store(Box::new(env.foundation.clone()))
    }

    /// The AGC genesis hash this account's payments are bound to (D-212).
    pub fn chain_genesis(&self) -> &[u8; 32] {
        &self.genesis
    }

    /// Blocks in an epoch on this account's network (Story 8.7a).
    pub fn blocks_per_epoch(&self) -> u64 {
        self.blocks_per_epoch
    }

    /// Whether the genesis has written the account.
    pub fn is_written(&self) -> bool {
        self.written.is_some()
    }

    /// The public balance: `None` before the genesis; after it, whatever the epoch boundaries have made it (Story 8.4).
    pub fn balance(&self) -> Option<u128> {
        self.written.as_ref().map(|w| w.balance)
    }

    pub fn signer_set(&self) -> Option<&FoundationSignerSet> {
        self.written.as_ref().map(|w| &*w.signers)
    }

    /// **The one write to the foundation table, anywhere**: balance zero and the genesis signer set, if and only if the table
    /// holds neither. Called once, by the genesis, inside the genesis batch.
    pub fn write_genesis(&mut self) -> Result<(), FoundationStoreError> {
        self.write_set(FoundationSignerSet::genesis_for(self.network)?)
    }

    pub(crate) fn write_set(&mut self, set: FoundationSignerSet) -> Result<(), FoundationStoreError> {
        if self.written.is_some() || self.store.get(&SIGNERS_KEY)?.is_some() || self.store.get(&BALANCE_KEY)?.is_some() {
            return Err(FoundationStoreError::AlreadyWritten);
        }
        self.store.put(&SIGNERS_KEY, &set.encode())?;
        self.store.put(&BALANCE_KEY, &0u128.to_be_bytes())?;
        self.written = Some(Written { balance: 0, signers: Arc::new(set), settled: None, paid: 0 });
        Ok(())
    }

    /// The height of the last boundary applied: this engine's tip for `check_aligned` (the 8th engine, D-79). `None` before the
    /// genesis boundary.
    pub fn tip_height(&self) -> Option<u64> {
        self.written.as_ref().and_then(|w| w.settled)
    }

    /// **The one function that changes the balance** (Story 8.4, `mechanisms.md` §6.5): settles the epoch boundary at `height`
    /// (a multiple of the account's epoch length; boundaries apply in order, once each): **mint if due, THEN decay, then the equal split**
    /// (`phase1_math::foundation::FoundationState::settle_epoch`, the one copy of the arithmetic). Stages three rows (the
    /// before-image, the balance, the settled pointer) and returns the `(city, amount)` credits the caller adds to the city
    /// counters in the same batch: exactly `FOUNDATION_SPILL_CITIES` of them, a number fixed in the design (I-10). The remainder
    /// of the split stays in the balance. It does not touch `already_generated_coins` (D-69).
    pub fn settle_boundary(&mut self, height: u64) -> Result<Vec<(u32, u128)>, FoundationStoreError> {
        let (state, (_owed, credits)) = self.settled_at(height)?;
        let before = self.written.as_ref().ok_or(FoundationStoreError::NotWritten)?.balance;
        self.store.put(&journal_key(height), &before.to_be_bytes())?;
        self.store.put(&BALANCE_KEY, &state.balance.to_be_bytes())?;
        self.store.put(&SETTLED_KEY, &height.to_be_bytes())?;
        let w = self.written.as_mut().expect("checked above");
        w.balance = state.balance;
        w.settled = Some(height);
        Ok(credits.iter().map(|(city, amount)| (u32::from(*city), *amount)).collect())
    }

    /// **Story 2.18: the credits the boundary at `height` WILL make, without writing**: exactly the `(city, amount)` list
    /// [`settle_boundary`](Self::settle_boundary) returns, from the same `settled_at`, so a pre-stage judging pass can replay a
    /// boundary block's spill into scratch city rows. Never mutates.
    pub fn boundary_credits(&self, height: u64) -> Result<Vec<(u32, u128)>, FoundationStoreError> {
        let (_state, (_owed, credits)) = self.settled_at(height)?;
        Ok(credits.iter().map(|(city, amount)| (u32::from(*city), *amount)).collect())
    }

    /// Story 8.5: the balance as it will stand once the boundary at `height` has settled (the current balance for a height that is
    /// not a boundary), WITHOUT writing: what a payment in that block is checked against. Never mutates.
    pub fn balance_after_boundary(&self, height: u64) -> Result<u128, FoundationStoreError> {
        let w = self.written.as_ref().ok_or(FoundationStoreError::NotWritten)?;
        if height % self.blocks_per_epoch != 0 {
            return Ok(w.balance);
        }
        Ok(self.settled_at(height)?.0.balance)
    }

    /// The boundary at `height` settled over the current balance, WITHOUT writing: the one statement of its preconditions and
    /// arithmetic, so what [`settle_boundary`](Self::settle_boundary) writes and what
    /// [`balance_after_boundary`](Self::balance_after_boundary) judges a payment against cannot drift apart.
    fn settled_at(
        &self,
        height: u64,
    ) -> Result<(phase1_math::foundation::FoundationState, phase1_math::foundation::Settlement), FoundationStoreError> {
        let w = self.written.as_ref().ok_or(FoundationStoreError::NotWritten)?;
        if height % self.blocks_per_epoch != 0 {
            return Err(FoundationStoreError::NotABoundary(height));
        }
        if w.settled != height.checked_sub(self.blocks_per_epoch) {
            return Err(FoundationStoreError::OutOfOrder { height, settled: w.settled });
        }
        // `settle_epoch` panics on overflow (the mint's add, then the decay's `* 995`); refuse instead, so a corrupt balance row is an
        // error and not a crash. Checked as if every epoch minted: stricter by one mint, which no reachable balance comes near.
        if w.balance
            .checked_add(phase1_math::foundation::FOUNDATION_MINT)
            .and_then(|b| b.checked_mul(phase1_math::STEP_NUM))
            .is_none()
        {
            return Err(FoundationStoreError::BalanceOverflow);
        }
        let mut state = phase1_math::foundation::FoundationState { balance: w.balance };
        let settlement = state.settle_epoch(&self.perm, height / self.blocks_per_epoch);
        Ok((state, settlement))
    }

    /// Story 8.5: the public record of payment `seq` (its height, amount and stated purpose), if it was made.
    pub fn payment_record(&self, seq: u64) -> Result<Option<PaymentRecord>, FoundationStoreError> {
        let Some(row) = self.store.get(&payment_record_key(seq))? else { return Ok(None) };
        if row.len() < 24 {
            return Err(FoundationStoreError::Malformed(format!("the record of payment {seq} was {} bytes", row.len())));
        }
        Ok(Some(PaymentRecord {
            height: u64::from_be_bytes(row[..8].try_into().expect("8 bytes")),
            amount: u64::from_be_bytes(row[8..16].try_into().expect("8 bytes")),
            fee: u64::from_be_bytes(row[16..24].try_into().expect("8 bytes")),
            purpose: row[24..].to_vec(),
        }))
    }

    /// Story 8.5: the payments made so far (the next `seq`, and the number of Foundation notes in the note tree).
    pub fn paid(&self) -> u64 {
        self.written.as_ref().map_or(0, |w| w.paid)
    }

    /// Story 8.5: judges `payments` (in `seq` order) against a balance of `start_balance` and the account's counter and signer set,
    /// as ONE all-or-nothing check over the whole block's payments (a local running balance, no write). ⛔ Authorised by the
    /// threshold set and by nothing else; ⛔ never more than the balance holds (R-14's shape: NOT the 10% cap, a city rule).
    pub fn check_payments(
        &self,
        height: u64,
        start_balance: u128,
        payments: &[FoundationPayment],
    ) -> Result<PaymentsOutcome, FoundationStoreError> {
        let w = self.written.as_ref().ok_or(FoundationStoreError::NotWritten)?;
        let mut balance = start_balance;
        let mut seq = w.paid;
        let mut total_fee = 0u128;
        for p in payments {
            p.check_form()?;
            // Story 12.9: one integer comparison. At or past the signed expiry is refused, by name.
            if height >= p.expiry_height {
                return Err(FoundationPaymentError::Expired { expiry_height: p.expiry_height, height }.into());
            }
            // Story 17.19 (DW-566, D-829 A5): and the other end. At most `height + FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS` (saturating, so no overflow: at any reachable height `u64::MAX` is too far).
            let limit = height.saturating_add(phase1_math::FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS);
            if p.expiry_height > limit {
                return Err(FoundationPaymentError::ExpiryTooFar { expiry_height: p.expiry_height, limit }.into());
            }
            if p.seq != seq {
                return Err(FoundationPaymentError::WrongSequence { expected: seq, got: p.seq }.into());
            }
            p.check_signatures(&w.signers, &self.genesis)?;
            let needed = u128::from(p.amount) + u128::from(p.fee);
            balance = balance
                .checked_sub(needed)
                .ok_or(FoundationPaymentError::ExceedsBalance { needed, balance })?;
            seq = seq.checked_add(1).ok_or(FoundationPaymentError::Overflow)?;
            total_fee = total_fee.checked_add(u128::from(p.fee)).ok_or(FoundationPaymentError::Overflow)?;
        }
        Ok(PaymentsOutcome { balance_after: balance, paid_after: seq, total_fee })
    }

    /// Story 8.5: applies `payments` to the CURRENT balance (so after the block's boundary, if it is one): re-checks them all, then
    /// stages three rows (the before-image `(balance, paid)`, the balance, `paid`) plus one public record per payment. A block with no payments writes nothing. It
    /// mints nothing and touches no other counter: the note leaves are the caller's.
    pub fn apply_payments(&mut self, height: u64, payments: &[FoundationPayment]) -> Result<(), FoundationStoreError> {
        if payments.is_empty() {
            return Ok(());
        }
        let w = self.written.as_ref().ok_or(FoundationStoreError::NotWritten)?;
        let outcome = self.check_payments(height, w.balance, payments)?;
        let mut before = [0u8; 24];
        before[..16].copy_from_slice(&w.balance.to_be_bytes());
        before[16..].copy_from_slice(&w.paid.to_be_bytes());
        self.store.put(&payment_journal_key(height), &before)?;
        self.store.put(&BALANCE_KEY, &outcome.balance_after.to_be_bytes())?;
        self.store.put(&PAID_KEY, &outcome.paid_after.to_be_bytes())?;
        for p in payments {
            let mut record = Vec::with_capacity(24 + p.purpose.len());
            record.extend_from_slice(&height.to_be_bytes());
            record.extend_from_slice(&p.amount.to_be_bytes());
            record.extend_from_slice(&p.fee.to_be_bytes());
            record.extend_from_slice(&p.purpose);
            self.store.put(&payment_record_key(p.seq), &record)?;
        }
        let w = self.written.as_mut().expect("checked above");
        w.balance = outcome.balance_after;
        w.paid = outcome.paid_after;
        Ok(())
    }

    /// Story 8.5: undoes the payments the block at exactly `height` applied (a no-op, no row read beyond the one lookup, if it
    /// applied none), whether or not that block is a boundary: the exact inverse of [`apply_payments`](Self::apply_payments). In a
    /// block that is both, call this BEFORE `rollback_to` (the reverse of apply).
    pub fn rollback_payments_at(&mut self, height: u64) -> Result<bool, FoundationStoreError> {
        self.written.as_ref().ok_or(FoundationStoreError::NotWritten)?;
        let Some(row) = self.store.get(&payment_journal_key(height))? else { return Ok(false) };
        let row: [u8; 24] = row
            .try_into()
            .map_err(|_| FoundationStoreError::Malformed(format!("the payment before-image at {height} was not 24 bytes")))?;
        let balance = u128::from_be_bytes(row[..16].try_into().expect("16 bytes"));
        let paid = u64::from_be_bytes(row[16..].try_into().expect("8 bytes"));
        // Checked before any write, so a malformed journal stages nothing. A before-image is written only by a block that paid at
        // least once, so it must leave at least one payment to undo, and every record it deletes must be that block's.
        let current = self.written.as_ref().expect("checked above").paid;
        if paid >= current {
            return Err(FoundationStoreError::Malformed(format!(
                "the payment before-image at {height} says {paid} payments were made before it, but only {current} have been in all"
            )));
        }
        for seq in paid..current {
            let at = self.payment_record(seq)?.map(|r| r.height);
            if at != Some(height) {
                return Err(FoundationStoreError::Malformed(format!(
                    "undoing the payments of block {height}: the record of payment {seq} is at {at:?}, not at {height}"
                )));
            }
        }
        self.store.put(&BALANCE_KEY, &balance.to_be_bytes())?;
        // An absent row is zero (a store that never paid has none), so undoing the first payment deletes it: exact, row for row.
        if paid == 0 {
            self.store.delete(&PAID_KEY)?;
        } else {
            self.store.put(&PAID_KEY, &paid.to_be_bytes())?;
        }
        for seq in paid..current {
            self.store.delete(&payment_record_key(seq))?;
        }
        self.store.delete(&payment_journal_key(height))?;
        let w = self.written.as_mut().expect("checked above");
        w.balance = balance;
        w.paid = paid;
        Ok(true)
    }

    /// ⭐ **The ONE statement of how a block's Foundation effects are undone** (Story 8.5, design note 7): the payments the block at
    /// `height` applied FIRST (by height, whether or not it is a boundary), THEN the boundary if that block was one: the exact
    /// reverse of apply (boundary, then payments). `rewind_one_block_checked` and the tests call this and nothing else.
    pub fn undo_block(&mut self, height: u64) -> Result<(), FoundationStoreError> {
        let new_height = height.checked_sub(1).ok_or(FoundationStoreError::CannotUndoGenesis)?;
        // Story 10.2: the term items are the LAST effect of a block, so they are undone FIRST.
        self.rollback_term_at(height)?;
        self.rollback_payments_at(height)?;
        if self.tip_height().is_some_and(|t| t > new_height) {
            self.rollback_to(new_height)?;
        }
        Ok(())
    }

    /// Story 8.6: the Foundation's CUMULATIVE ISSUANCE: everything minted up to the last settled boundary, derived from the
    /// `settled` pointer alone (`phase1_math::foundation::cumulative_issuance`, the one copy), so there is no new stored row to
    /// drift from it. Exactly `3,000,000 AGC x year boundaries crossed` (the genesis is the first). It counts what was MINTED, not
    /// what is held: the balance decays outward to cities, this never falls. `None` before the genesis boundary.
    /// ⛔ A THIRD stream beside the block reward and the zone deposits: it never enters `already_generated_coins` (D-69).
    pub fn cumulative_issuance(&self) -> Option<u128> {
        let settled = self.written.as_ref()?.settled?;
        Some(phase1_math::foundation::cumulative_issuance(settled / self.blocks_per_epoch))
    }

    /// Undoes every boundary above `target_height`, newest first, by writing back the before-image: the exact inverse of
    /// [`settle_boundary`](Self::settle_boundary). A block that is not a boundary has nothing here (no row, no work). Every
    /// before-image is read before anything is written.
    pub fn rollback_to(&mut self, target_height: u64) -> Result<(), FoundationStoreError> {
        let w = self.written.as_ref().ok_or(FoundationStoreError::NotWritten)?;
        let mut undo = Vec::new();
        let mut at = w.settled;
        while let Some(h) = at.filter(|h| *h > target_height) {
            let row = self.store.get(&journal_key(h))?.ok_or(FoundationStoreError::MissingJournalRecord(h))?;
            let before: [u8; 16] = row
                .try_into()
                .map_err(|_| FoundationStoreError::Malformed(format!("the before-image at {h} was not 16 bytes")))?;
            undo.push((h, u128::from_be_bytes(before)));
            at = h.checked_sub(self.blocks_per_epoch);
            if at.is_none() {
                return Err(FoundationStoreError::CannotUndoGenesis);
            }
        }
        for (h, before) in undo {
            let previous = h - self.blocks_per_epoch;
            self.store.put(&BALANCE_KEY, &before.to_be_bytes())?;
            self.store.put(&SETTLED_KEY, &previous.to_be_bytes())?;
            self.store.delete(&journal_key(h))?;
            let w = self.written.as_mut().expect("checked above");
            w.balance = before;
            w.settled = Some(previous);
        }
        Ok(())
    }
}

/// Story 26.2 (D-919, D-925): the rules of this file that the genesis manifest carries, each read from the constant itself.
pub(crate) fn genesis_values() -> Vec<(&'static str, String)> {
    vec![
        ("FOUNDATION_SIGNATURE_WIRE_BYTES", FOUNDATION_SIGNATURE_WIRE_BYTES.to_string()),
        ("FOUNDATION_PAYMENT_DOMAIN", hex::encode(FOUNDATION_PAYMENT_DOMAIN)),
    ]
}

#[cfg(test)]
mod tests;

// Story 16.7: the signing steps and the published 2-of-3 test set.
#[cfg(test)]
mod tests_16_7;
