// Copyright 2026. The AggoraCoin Project
//
// Story 16.24 (D-812, D-814): **a city's signing key MAY be replaced after genesis, by a re-key that TWO different keys sign.**
// `docs/mechanisms.md` §5 item 11 is the rule; §2 defines every constant used here (`REKEY_DELAY_EPOCHS`, `REKEY_BATCH_MAX_ENTRIES`,
// `REKEY_ITEM_MAX_BYTES`, `REKEY_ITEMS_PER_BLOCK`, `REKEY_VALID_EPOCHS`, and `REMOVAL_REASON_MAX_BYTES` for the reason) and this file defines
// none; the model of what a sealed re-key does is `phase1_math::rekey` (NFR4), which this file calls and never restates.
//
// **The carriage.** A batch is the THIRD kind of item of the Foundation's fifth body list (tag `0x02` of `TermItem`, beside the seal and the
// chunk), so it adds no list, no byte to a block that carries none, and moves no `body_root` layout (the list's label is not renamed). It rides
// inside `M3_BLOCK_SHARE`'s budget, behind every city item in the template, and the Foundation's balance pays its fee as it pays every term item's.
//
// **The two signatures.** One body, two tags (`AGC/v1/rekey-foundation`, `AGC/v1/rekey-founder`): the Foundation's signer set signs under the
// first, the founder checkpoint set under the second, each chain-bound (`mechanisms.md` §1.2, D-212). The Foundation half is judged by
// `check_signature_set`, THE one statement of its signature rule (⭐ Story 23.4: hybrid signatures, at most `MAX_FOUNDATION_SIGNATURES`). The
// founder half (⭐ Story 23.5, D-844, D-846: hybrid too, and EXACTLY ONE signature) is judged by [`check_founder_cheap`] and
// [`check_founder_slh_dsa`] with the same index and threshold rules, over the set and threshold of `CheckpointPolicy::for_network`, so the
// `localnet-checkpoint-signer` build feature is handled in ONE place. A batch whose two roles share a key, or EITHER 32-byte half of a key, is
// refused even though each signature verifies under its own tag (`RekeySameKeyBothRoles`): one stolen secret re-keys nothing.
//
// **The state, one table, one journal.** Two row families in the Foundation table, written by `apply_term`'s pass and journalled under the SAME
// per-height undo log as the seal and chunk rows (`term.rs`, `0x70`), so a rewind restores them byte for byte and there is no second undo
// mechanism:
//
//   rows (first byte; none collides with 0x00-0x03, 0x10, 0x20, 0x30 or term.rs's 0x40-0x80):
//   0x90 ‖ city (4, BE)   → the city's key record: latest (revision 4, key 64, seal_height 8, switch_epoch 4 = 80 B) ‖ flag (1) ‖ [previous
//                           (revision 4, key 64, switch_epoch 4 = 72 B) when the flag is 1]: 81 or 153 bytes (Story 23.3: the key is the 64-byte hybrid key)
//   0xA0 ‖ half (32)      → the city (4, BE) that was ever given that HALF (Ed25519 or SLH-DSA) by a re-key: reserved FOR EVER (a retired half never returns;
//                           a re-key writes two rows, one per half, Story 23.3, D-844)
//
// ⛔ The genesis key table (`city_keys.rs`, one row checked against `CITY_KEYS_SHA256` at every start) is NEVER rewritten: a record OVERLAYS it. The
// key in force is read, never applied (`CityKeys::key_at`), so there is no sweep and a reorg across the switch needs no write (I11, D-129).
use std::collections::HashSet;

use phase1_math::rekey::{CityKeyRecord, KeyVersion, RekeyError};
use sha2::Digest;

use super::{
    check_cheap_halves,
    check_signature_set,
    purpose_char_is_blank,
    purpose_char_is_not_text,
    put_signature,
    term::{take, take_array, Pending, TermError},
    FoundationAccount,
    FoundationPaymentError,
    FoundationSignature,
    FoundationSignerSet,
    FoundationStoreError,
    FOUNDATION_SIGNATURE_WIRE_BYTES,
    MAX_FOUNDATION_SIGNATURES,
};
use crate::chain_storage::{
    authority_sig::{self, HybridPublicKey, HybridSecret},
    key_check::usable_hybrid_key,
};
use phase1_math::{key_halves, HYBRID_KEY_BYTES, HYBRID_SIGNATURE_BYTES};

/// The domain tag of the digest the Foundation's signers sign over a re-key batch (`P(tag)` of `mechanisms.md` §1.2 begins it, D-212). Defined by
/// `mechanisms.md` §5 item 11, once.
pub const REKEY_FOUNDATION_DOMAIN: &[u8] = b"AGC/v1/rekey-foundation";
/// The domain tag of the digest the founder checkpoint set signs over the SAME batch body.
pub const REKEY_FOUNDER_DOMAIN: &[u8] = b"AGC/v1/rekey-founder";
const _: () = assert!(REKEY_FOUNDATION_DOMAIN.len() <= phase1_math::CHAIN_TAG_MAX_BYTES);
const _: () = assert!(REKEY_FOUNDER_DOMAIN.len() <= phase1_math::CHAIN_TAG_MAX_BYTES);

/// The wire tag of a [`CityRekeyBatch`] among the fifth list's items (the seal is `0x00`, the chunk `0x01`).
pub(super) const TAG_REKEY: u8 = 0x02;
/// One entry on the wire: city, new key, revision. ⭐ Story 23.3 (D-844): the new key is the 64-byte hybrid key, so an entry is 72 bytes.
pub const REKEY_ENTRY_WIRE: usize = 4 + phase1_math::HYBRID_KEY_BYTES + 4;
/// A batch's fixed part: tag, `not_after_epoch`, reason code, reason length, entry count, the two signature counts.
const REKEY_FIXED_WIRE: usize = 1 + 4 + 2 + 2 + 2 + 1 + 1;
/// A key-record row: the latest version (revision, key, seal height, switch epoch), a flag, and the previous version (revision, key, switch epoch).
const LATEST_ROW_BYTES: usize = 4 + phase1_math::HYBRID_KEY_BYTES + 8 + 4;
const PREVIOUS_ROW_BYTES: usize = 4 + phase1_math::HYBRID_KEY_BYTES + 4;

const RECORD_KEY: u8 = 0x90;
const NAMED_KEY: u8 = 0xA0;

/// **A founder signature** over [`founder_digest`](CityRekeyBatch::founder_digest): the hybrid signature of `mechanisms.md` §1.5 (Story 23.5).
pub type FounderSignature = [u8; HYBRID_SIGNATURE_BYTES];

/// One founder signature on the wire: index and the hybrid signature.
pub const FOUNDER_SIGNATURE_WIRE_BYTES: usize = 4 + HYBRID_SIGNATURE_BYTES;

/// **A re-key's founder half carries exactly one signature** (D-846; D-801: one founder key). `mechanisms.md` §5 item 11 states the rule.
pub const REKEY_FOUNDER_SIGNATURES: usize = 1;

// A founder threshold above what the founder half carries would pass `CheckpointPolicy::new` (which takes up to `MAX_CHECKPOINT_SIGNATURES`) and be refused
// by `FounderKeySet::new` on the first block with a re-key. Tied here, so such a constant does not build: a founder multisig needs the re-key format changed
// too, not the constant alone.
const _: () = assert!(tari_transaction_components::consensus::consensus_constants::FOUNDER_CHECKPOINT_THRESHOLD <= REKEY_FOUNDER_SIGNATURES);

// A full batch with the longest reason, the most Foundation signatures an item may carry and the one founder signature, all hybrid, fits the item
// bound: 32,609 bytes (`mechanisms.md` §2's `REKEY_BATCH_MAX_ENTRIES` row).
const REKEY_MAX_BATCH_WIRE: usize = REKEY_FIXED_WIRE +
    phase1_math::REMOVAL_REASON_MAX_BYTES +
    MAX_FOUNDATION_SIGNATURES * FOUNDATION_SIGNATURE_WIRE_BYTES +
    REKEY_FOUNDER_SIGNATURES * FOUNDER_SIGNATURE_WIRE_BYTES +
    phase1_math::REKEY_BATCH_MAX_ENTRIES * REKEY_ENTRY_WIRE;
const _: () = assert!(REKEY_MAX_BATCH_WIRE <= phase1_math::REKEY_ITEM_MAX_BYTES);
const _: () = assert!(REKEY_MAX_BATCH_WIRE == 32_609);

/// **The founder checkpoint set as a re-key reads it:** hybrid keys (Story 23.5) and a threshold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FounderKeySet {
    keys: Vec<HybridPublicKey>,
    threshold: u32,
}

impl FounderKeySet {
    /// Rejects no key, a threshold of zero, above the number of keys or above the one signature a re-key's founder half carries, an unusable
    /// hybrid key and a HALF used twice.
    pub fn new(keys: Vec<HybridPublicKey>, threshold: u32) -> Result<Self, FoundationStoreError> {
        if keys.is_empty() {
            return Err(FoundationStoreError::NoSigners);
        }
        if threshold == 0 {
            return Err(FoundationStoreError::ThresholdZero);
        }
        if usize::try_from(threshold).map_or(true, |t| t > keys.len()) {
            return Err(FoundationStoreError::ThresholdAboveSigners { threshold, signers: keys.len() });
        }
        if usize::try_from(threshold).map_or(true, |t| t > REKEY_FOUNDER_SIGNATURES) {
            return Err(FoundationStoreError::FounderThresholdAboveItemCap { threshold, max: REKEY_FOUNDER_SIGNATURES });
        }
        for (index, key) in keys.iter().enumerate() {
            usable_hybrid_key(key).map_err(|why| FoundationStoreError::BadSigner { index, why })?;
            let (ed, slh) = key_halves(key);
            let shares = |other: &HybridPublicKey| {
                let (e, s) = key_halves(other);
                ed == e || ed == s || slh == e || slh == s
            };
            if let Some(first) = keys[..index].iter().position(shares) {
                return Err(FoundationStoreError::DuplicateSigner { first, second: index });
            }
        }
        Ok(FounderKeySet { keys, threshold })
    }

    pub fn keys(&self) -> &[HybridPublicKey] {
        &self.keys
    }

    pub fn threshold(&self) -> u32 {
        self.threshold
    }

    /// Every 32-byte half of every key.
    fn halves(&self) -> impl Iterator<Item = [u8; 32]> + '_ {
        self.keys.iter().flat_map(|k| {
            let (ed, slh) = key_halves(k);
            [*ed, *slh]
        })
    }

    fn key_at(&self, index: u32) -> Result<&HybridPublicKey, FoundationPaymentError> {
        usize::try_from(index)
            .ok()
            .and_then(|i| self.keys.get(i))
            .ok_or(FoundationPaymentError::SignerIndexOutOfRange { index, signers: self.keys.len() })
    }
}

/// A founder half never carries more than [`REKEY_FOUNDER_SIGNATURES`]: judged before any signature.
fn check_founder_count(signatures: &[(u32, FounderSignature)]) -> Result<(), FoundationPaymentError> {
    if signatures.len() > REKEY_FOUNDER_SIGNATURES {
        return Err(FoundationPaymentError::TooManySignatures { have: signatures.len(), max: REKEY_FOUNDER_SIGNATURES });
    }
    Ok(())
}

/// **The founder half's cheap rules**, which cost no SLH-DSA: the count (at most one), the index order and range, the Ed25519 half, and at
/// least the threshold. A signature this process already verified in full is not checked again.
fn check_founder_cheap(set: &FounderKeySet, digest: &[u8; 32], signatures: &[(u32, FounderSignature)]) -> Result<(), FoundationPaymentError> {
    check_founder_count(signatures)?;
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
        super::count_signature_verify();
        if !authority_sig::ed25519_half_verifies(key, digest, sig) {
            return Err(FoundationPaymentError::BadSignature { index: *index });
        }
    }
    if signatures.len() < usize::try_from(set.threshold).unwrap_or(usize::MAX) {
        return Err(FoundationPaymentError::ThresholdNotMet { have: signatures.len(), need: set.threshold });
    }
    Ok(())
}

/// The founder half's second pass: each signature in full, through the one hybrid verifier and its memory of passes. ⛔ Called only after
/// [`check_founder_cheap`] passed over the same list.
fn check_founder_slh_dsa(set: &FounderKeySet, digest: &[u8; 32], signatures: &[(u32, FounderSignature)]) -> Result<(), FoundationPaymentError> {
    for (index, sig) in signatures {
        if !authority_sig::verify_remembered(set.key_at(*index)?, digest, sig) {
            return Err(FoundationPaymentError::BadSignature { index: *index });
        }
    }
    Ok(())
}

/// One city's entry in a batch: the new key and the per-city revision (the replay defence).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RekeyEntry {
    pub city: u32,
    pub new_key: phase1_math::CityPublicKey,
    pub revision: u32,
}

/// **A city re-key batch** (`mechanisms.md` §5 item 11): many `(city, new key, revision)` entries under ONE pair of signature sets. A single re-key is a
/// batch of one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CityRekeyBatch {
    /// The last epoch this batch may be included at; it is includable only from `not_after_epoch − REKEY_VALID_EPOCHS`.
    pub not_after_epoch: u32,
    pub reason_code: u16,
    pub reason_text: Vec<u8>,
    /// Strictly ascending by city.
    pub entries: Vec<RekeyEntry>,
    /// `(signer index, hybrid signature)` over [`foundation_digest`](Self::foundation_digest), indices strictly increasing, into the Foundation's signer
    /// set, at most `MAX_FOUNDATION_SIGNATURES` (Story 23.4).
    pub foundation_signatures: Vec<(u32, FoundationSignature)>,
    /// `(index, hybrid signature)` over [`founder_digest`](Self::founder_digest), into the founder checkpoint key set: exactly one when judged
    /// (D-846, Story 23.5).
    pub founder_signatures: Vec<(u32, FounderSignature)>,
}

/// What the state says of a city at an epoch, for the re-key's roster rules. Supplied by the node (`CityCounters`), never recomputed here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CityStanding {
    /// On the live roster and not removed.
    Live,
    /// On no roster (not a genesis city, not an added one).
    NotOnRoster,
    /// An added city whose admission epoch has not come.
    NotYetAdmitted { admission_epoch: u32 },
    /// Removed by a term decision (permanent, D-215).
    Removed,
}

/// `(city, epoch)` to that city's standing at that epoch; `Err` is a store this machine could not read (never a verdict on a block).
pub type StandingFn<'a> = &'a dyn Fn(u32, u32) -> Result<CityStanding, String>;

impl CityRekeyBatch {
    /// The exact length of this batch's encoding, by arithmetic (what its fee is charged on and what the block's weight counts).
    pub fn wire_len(&self) -> usize {
        REKEY_FIXED_WIRE +
            self.reason_text.len() +
            REKEY_ENTRY_WIRE * self.entries.len() +
            FOUNDATION_SIGNATURE_WIRE_BYTES * self.foundation_signatures.len() +
            FOUNDER_SIGNATURE_WIRE_BYTES * self.founder_signatures.len()
    }

    /// The digest one half signs: `SHA-256(P(tag) ‖ not_after_epoch ‖ reason_code ‖ reason_len ‖ reason_text ‖ n ‖ n × (city ‖ new_key ‖ revision))`, every
    /// integer big-endian, `P` the chain prefix over `genesis` (D-212). The signatures are not in it; the two halves sign the same body under their own tag.
    fn digest_under(&self, tag: &'static [u8], genesis: &[u8; 32]) -> [u8; 32] {
        let mut h = crate::chain_storage::chain_binding::prefixed_hasher(tag, genesis);
        h.update(self.not_after_epoch.to_be_bytes());
        h.update(self.reason_code.to_be_bytes());
        h.update(u16::try_from(self.reason_text.len()).unwrap_or(u16::MAX).to_be_bytes());
        h.update(&self.reason_text);
        h.update(u16::try_from(self.entries.len()).unwrap_or(u16::MAX).to_be_bytes());
        for e in &self.entries {
            h.update(e.city.to_be_bytes());
            h.update(e.new_key);
            h.update(e.revision.to_be_bytes());
        }
        h.finalize().into()
    }

    /// **The digest the Foundation's signers sign** (`AGC/v1/rekey-foundation`).
    pub fn foundation_digest(&self, genesis: &[u8; 32]) -> [u8; 32] {
        self.digest_under(REKEY_FOUNDATION_DOMAIN, genesis)
    }

    /// **The digest the founder checkpoint set signs** (`AGC/v1/rekey-founder`): the same body, the other tag.
    pub fn founder_digest(&self, genesis: &[u8; 32]) -> [u8; 32] {
        self.digest_under(REKEY_FOUNDER_DOMAIN, genesis)
    }

    /// **Story 16.7's seam: signs this batch as signer `index` of the Foundation's set with the hybrid secrets `secret` (Story 23.4), over
    /// [`foundation_digest`](Self::foundation_digest) and no other bytes** (the tool builds no preimage). Replaces a signature at that index; the
    /// list stays sorted by index.
    pub fn sign_foundation_as(&mut self, genesis: &[u8; 32], index: u32, secret: &HybridSecret) {
        let signature = secret.sign(&self.foundation_digest(genesis));
        put_signature(&mut self.foundation_signatures, index, signature);
    }

    /// The founder half's signing step: signs [`founder_digest`](Self::founder_digest) with the hybrid secrets `secret` (Story 23.5) as key
    /// `index` of the founder checkpoint set.
    pub fn sign_founder_as(&mut self, genesis: &[u8; 32], index: u32, secret: &HybridSecret) {
        let signature = secret.sign(&self.founder_digest(genesis));
        put_signature(&mut self.founder_signatures, index, signature);
    }

    /// **Story 18.19: the Foundation half alone, judged against `set`** with the signature rule of the apply (`check_signature_set` over
    /// [`foundation_digest`](Self::foundation_digest)). For an offline signer; no block is judged through this.
    pub fn verify_foundation_half(&self, genesis: &[u8; 32], set: &FoundationSignerSet) -> Result<(), TermError> {
        check_signature_set(set, &self.foundation_digest(genesis), &self.foundation_signatures).map_err(TermError::RekeyFoundationSignature)
    }

    /// **Whether the Ed25519 half of any Foundation signature on this batch was made by the Ed25519 key `key`** (Story 23.4). The signing tool's
    /// one-secret-in-both-roles refusal asks this of the other role's half before it signs. No block is judged through this.
    pub fn foundation_half_signed_by_ed25519(&self, genesis: &[u8; 32], key: &[u8; 32]) -> bool {
        signed_by_ed25519(&self.foundation_signatures, &self.foundation_digest(genesis), key)
    }

    /// **The same question of the founder half** (Story 23.5).
    pub fn founder_half_signed_by_ed25519(&self, genesis: &[u8; 32], key: &[u8; 32]) -> bool {
        signed_by_ed25519(&self.founder_signatures, &self.founder_digest(genesis), key)
    }

    /// Story 18.19: the founder half alone, over [`founder_digest`](Self::founder_digest).
    pub fn verify_founder_half(&self, genesis: &[u8; 32], set: &FounderKeySet) -> Result<(), TermError> {
        let digest = self.founder_digest(genesis);
        check_founder_cheap(set, &digest, &self.founder_signatures)
            .and_then(|()| check_founder_slh_dsa(set, &digest, &self.founder_signatures))
            .map_err(TermError::RekeyFounderSignature)
    }

    /// **Whether the SLH-DSA half of any Foundation signature on this batch was made by the SLH-DSA half of `key`** (Story 23.5). The batch file carries
    /// signer indices and signatures, not keys, so the tool asks by verifying: two keys that share only their SLH-DSA half are one secret in two roles.
    /// No block is judged through this.
    pub fn foundation_half_signed_by_slh_dsa(&self, genesis: &[u8; 32], key: &HybridPublicKey) -> bool {
        signed_by_slh_dsa(&self.foundation_signatures, &self.foundation_digest(genesis), key)
    }

    /// **The same question of the founder half** (Story 23.5).
    pub fn founder_half_signed_by_slh_dsa(&self, genesis: &[u8; 32], key: &HybridPublicKey) -> bool {
        signed_by_slh_dsa(&self.founder_signatures, &self.founder_digest(genesis), key)
    }

    /// **Both halves and the two-roles rule**, in the order every judge of a batch uses (Story 23.4, DW-1572; Story 23.5): the cheap checks of
    /// the Foundation half, then of the founder half, then the SLH-DSA halves of the Foundation's, then of the founder's, so no SLH-DSA is
    /// computed for a batch with a bad Ed25519 signature anywhere in it; then the two roles must not share a key or either half of one.
    fn check_both_halves(&self, genesis: &[u8; 32], foundation: &FoundationSignerSet, founder: Option<&FounderKeySet>) -> Result<(), TermError> {
        let digest = self.foundation_digest(genesis);
        let cheap = check_cheap_halves(foundation, &digest, &self.foundation_signatures).map_err(TermError::RekeyFoundationSignature)?;
        let Some(founder) = founder else { return Err(TermError::RekeyNoFounderKeys) };
        let founder_digest = self.founder_digest(genesis);
        check_founder_cheap(founder, &founder_digest, &self.founder_signatures).map_err(TermError::RekeyFounderSignature)?;
        cheap.check_slh_dsa_halves().map_err(TermError::RekeyFoundationSignature)?;
        check_founder_slh_dsa(founder, &founder_digest, &self.founder_signatures).map_err(TermError::RekeyFounderSignature)?;
        // Every index is in range now (the signature rule checked it): the keys that signed. Stories 23.4 and 23.5: BOTH halves of each key of
        // BOTH roles, so a half shared between the two refuses the batch whichever half it is and whichever position it holds.
        let by_foundation: HashSet<[u8; 32]> = self
            .foundation_signatures
            .iter()
            .filter_map(|(i, _)| foundation.signers().get(*i as usize))
            .flat_map(|k| {
                let (ed, slh) = key_halves(k);
                [*ed, *slh]
            })
            .collect();
        let shared = self.founder_signatures.iter().filter_map(|(i, _)| founder.keys().get(*i as usize)).any(|k| {
            let (ed, slh) = key_halves(k);
            by_foundation.contains(ed) || by_foundation.contains(slh)
        });
        if shared {
            return Err(TermError::RekeySameKeyBothRoles);
        }
        Ok(())
    }

    /// **Story 18.19: everything of a batch that needs no chain**: the form rules, both halves and the two-roles rule, for the offline tool's
    /// check. Since Story 23.4 the apply (`term_apply_rekey`) judges the halves and the two roles through the SAME function
    /// (`check_both_halves`); `story_18_19_the_offline_check_agrees_with_the_apply` holds the two together.
    pub fn verify_halves(&self, genesis: &[u8; 32], foundation: &FoundationSignerSet, founder: &FounderKeySet) -> Result<(), TermError> {
        self.check_form()?;
        self.check_both_halves(genesis, foundation, Some(founder))
    }

    pub(super) fn write(&self, out: &mut Vec<u8>) {
        out.push(TAG_REKEY);
        out.extend_from_slice(&self.not_after_epoch.to_le_bytes());
        out.extend_from_slice(&self.reason_code.to_le_bytes());
        // A count or length that does not fit its field is written saturated, and `check_form` refuses it (the wire would read back differently).
        out.extend_from_slice(&u16::try_from(self.reason_text.len()).unwrap_or(u16::MAX).to_le_bytes());
        out.extend_from_slice(&self.reason_text);
        out.extend_from_slice(&u16::try_from(self.entries.len()).unwrap_or(u16::MAX).to_le_bytes());
        for e in &self.entries {
            out.extend_from_slice(&e.city.to_le_bytes());
            out.extend_from_slice(&e.new_key);
            out.extend_from_slice(&e.revision.to_le_bytes());
        }
        write_signatures(out, &self.foundation_signatures);
        write_signatures(out, &self.founder_signatures);
    }

    /// Reads a batch AFTER its tag byte. Every count is bounded BEFORE anything is allocated, so a declared count cannot make the decode hold more than a
    /// batch can be.
    pub(super) fn read(input: &mut &[u8]) -> Result<Self, &'static str> {
        let not_after_epoch = u32::from_le_bytes(take_array(input)?);
        let reason_code = u16::from_le_bytes(take_array(input)?);
        let len = usize::from(u16::from_le_bytes(take_array(input)?));
        if len > phase1_math::REMOVAL_REASON_MAX_BYTES {
            return Err("a re-key reason longer than REMOVAL_REASON_MAX_BYTES");
        }
        let reason_text = take(input, len)?.to_vec();
        let n = usize::from(u16::from_le_bytes(take_array(input)?));
        if n > phase1_math::REKEY_BATCH_MAX_ENTRIES {
            return Err("more entries than a re-key batch can hold");
        }
        let mut entries = Vec::with_capacity(n.min(input.len() / REKEY_ENTRY_WIRE));
        for _ in 0..n {
            entries.push(RekeyEntry {
                city: u32::from_le_bytes(take_array(input)?),
                new_key: take_array(input)?,
                revision: u32::from_le_bytes(take_array(input)?),
            });
        }
        let foundation_signatures =
            read_signatures::<HYBRID_SIGNATURE_BYTES>(input, MAX_FOUNDATION_SIGNATURES, "more signatures than MAX_FOUNDATION_SIGNATURES")?;
        let founder_signatures = read_signatures::<HYBRID_SIGNATURE_BYTES>(
            input,
            REKEY_FOUNDER_SIGNATURES,
            "a re-key's founder half carries exactly one signature",
        )?;
        Ok(CityRekeyBatch { not_after_epoch, reason_code, reason_text, entries, foundation_signatures, founder_signatures })
    }

    /// **The checks that need no state and no signature** (every form row of `mechanisms.md` §5 item 11). The epoch window is the state's.
    pub fn check_form(&self) -> Result<(), TermError> {
        let n = self.entries.len();
        if n == 0 || n > phase1_math::REKEY_BATCH_MAX_ENTRIES {
            return Err(TermError::RekeyEntryCount { count: n, max: phase1_math::REKEY_BATCH_MAX_ENTRIES });
        }
        let len = self.wire_len();
        if len > phase1_math::REKEY_ITEM_MAX_BYTES {
            return Err(TermError::RekeyTooLarge { len, max: phase1_math::REKEY_ITEM_MAX_BYTES });
        }
        // Story 23.5 (D-846): never a second founder signature. None is a form a batch may have while it is being signed; the signature rule
        // refuses it when it is judged.
        check_founder_count(&self.founder_signatures).map_err(TermError::RekeyFounderSignature)?;
        if self.reason_text.len() > phase1_math::REMOVAL_REASON_MAX_BYTES {
            return Err(TermError::RekeyReasonTooLong { len: self.reason_text.len(), max: phase1_math::REMOVAL_REASON_MAX_BYTES });
        }
        let text = std::str::from_utf8(&self.reason_text).map_err(|_| TermError::RekeyReasonNotText)?;
        if text.chars().any(purpose_char_is_not_text) {
            return Err(TermError::RekeyReasonNotText);
        }
        if text.chars().all(purpose_char_is_blank) {
            return Err(TermError::RekeyReasonMissing);
        }
        let mut previous: Option<u32> = None;
        for e in &self.entries {
            if let Some(p) = previous.filter(|p| *p >= e.city) {
                return Err(TermError::RekeyEntriesNotAscending { previous: p, city: e.city });
            }
            previous = Some(e.city);
            if e.city >= phase1_math::CITY_ID_BOUND {
                return Err(TermError::RekeyCityOutOfBound { city: e.city });
            }
        }
        Ok(())
    }
}

/// Whether the Ed25519 half of any of `signatures` over `digest` was made by the Ed25519 key `key`.
fn signed_by_ed25519(signatures: &[(u32, [u8; HYBRID_SIGNATURE_BYTES])], digest: &[u8; 32], key: &[u8; 32]) -> bool {
    let mut hybrid = [0u8; HYBRID_KEY_BYTES];
    hybrid[..32].copy_from_slice(key);
    signatures.iter().any(|(_, signature)| authority_sig::ed25519_half_verifies(&hybrid, digest, signature))
}

/// Whether the SLH-DSA half of any of `signatures` over `digest` was made by the SLH-DSA half of `key`.
fn signed_by_slh_dsa(signatures: &[(u32, [u8; HYBRID_SIGNATURE_BYTES])], digest: &[u8; 32], key: &HybridPublicKey) -> bool {
    signatures.iter().any(|(_, signature)| authority_sig::slh_dsa_half_made_by(key, digest, signature))
}

/// One half on the wire: a count byte, then `index ‖ signature` for each.
fn write_signatures<const N: usize>(out: &mut Vec<u8>, signatures: &[(u32, [u8; N])]) {
    out.push(u8::try_from(signatures.len()).unwrap_or(u8::MAX));
    for (index, signature) in signatures {
        out.extend_from_slice(&index.to_le_bytes());
        out.extend_from_slice(signature);
    }
}

/// The inverse of [`write_signatures`]; the count is bounded by `max` before anything is allocated.
fn read_signatures<const N: usize>(input: &mut &[u8], max: usize, too_many: &'static str) -> Result<Vec<(u32, [u8; N])>, &'static str> {
    let s = usize::from(take_array::<1>(input)?[0]);
    if s > max {
        return Err(too_many);
    }
    let mut out = Vec::with_capacity(s);
    for _ in 0..s {
        out.push((u32::from_le_bytes(take_array(input)?), take_array::<N>(input)?));
    }
    Ok(out)
}

/// A city's stored key record and the height of the block that sealed its latest re-key (public, for a watcher).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoredKeyRecord {
    pub record: CityKeyRecord,
    pub seal_height: u64,
}

fn record_key(city: u32) -> Vec<u8> {
    let mut k = vec![RECORD_KEY];
    k.extend_from_slice(&city.to_be_bytes());
    k
}

fn named_key(key: &[u8; 32]) -> Vec<u8> {
    let mut k = vec![NAMED_KEY];
    k.extend_from_slice(key);
    k
}

fn encode_record(stored: &StoredKeyRecord) -> Vec<u8> {
    let r = &stored.record;
    let mut out = Vec::with_capacity(LATEST_ROW_BYTES + 1 + PREVIOUS_ROW_BYTES);
    out.extend_from_slice(&r.latest.revision.to_be_bytes());
    out.extend_from_slice(&r.latest.key);
    out.extend_from_slice(&stored.seal_height.to_be_bytes());
    out.extend_from_slice(&r.latest.switch_epoch.to_be_bytes());
    match &r.previous {
        None => out.push(0),
        Some(p) => {
            out.push(1);
            out.extend_from_slice(&p.revision.to_be_bytes());
            out.extend_from_slice(&p.key);
            out.extend_from_slice(&p.switch_epoch.to_be_bytes());
        },
    }
    out
}

fn decode_record(city: u32, row: &[u8]) -> Result<StoredKeyRecord, FoundationStoreError> {
    let bad = |why: &str| FoundationStoreError::from(TermError::Malformed(format!("the key record of city {city}: {why}")));
    if row.len() < LATEST_ROW_BYTES + 1 {
        return Err(bad("too short"));
    }
    let u32_at = |at: usize| u32::from_be_bytes(row[at..at + 4].try_into().expect("4 bytes"));
    let latest = KeyVersion {
        revision: u32_at(0),
        key: row[4..4 + HYBRID_KEY_BYTES].try_into().expect("64 bytes"),
        switch_epoch: u32_at(4 + HYBRID_KEY_BYTES + 8),
    };
    let seal_height = u64::from_be_bytes(row[4 + HYBRID_KEY_BYTES..4 + HYBRID_KEY_BYTES + 8].try_into().expect("8 bytes"));
    let previous = match (row[LATEST_ROW_BYTES], row.len()) {
        (0, n) if n == LATEST_ROW_BYTES + 1 => None,
        (1, n) if n == LATEST_ROW_BYTES + 1 + PREVIOUS_ROW_BYTES => {
            let at = LATEST_ROW_BYTES + 1;
            Some(KeyVersion {
                revision: u32_at(at),
                key: row[at + 4..at + 4 + HYBRID_KEY_BYTES].try_into().expect("64 bytes"),
                switch_epoch: u32_at(at + 4 + HYBRID_KEY_BYTES),
            })
        },
        _ => return Err(bad("a flag or length that is not a record's")),
    };
    Ok(StoredKeyRecord { record: CityKeyRecord { latest, previous }, seal_height })
}

/// Every HALF of every genesis city key of `network`, as a set (built once per process and network: 28,414 keys, 56,828 halves). A batch's distinctness test asks it.
fn genesis_key_set(network: tari_common::configuration::Network) -> Result<std::sync::Arc<HashSet<[u8; 32]>>, FoundationStoreError> {
    use std::sync::{Arc, OnceLock};
    static LOCALNET: OnceLock<Arc<HashSet<[u8; 32]>>> = OnceLock::new();
    static OTHER: OnceLock<Arc<HashSet<[u8; 32]>>> = OnceLock::new();
    let cell = if network == tari_common::configuration::Network::LocalNet { &LOCALNET } else { &OTHER };
    if let Some(s) = cell.get() {
        return Ok(s.clone());
    }
    let set = crate::chain_storage::city_keys::CityKeySet::frozen_for(network)
        .map_err(|e| TermError::Malformed(format!("the genesis city key set: {e}")))?;
    Ok(cell
        .get_or_init(|| {
            Arc::new(
                set.iter()
                    .flat_map(|k| {
                        let (ed, slh) = key_halves(k);
                        [*ed, *slh]
                    })
                    .collect(),
            )
        })
        .clone())
}

/// **The founder checkpoint set as a signer set**: the keys and threshold of `CheckpointPolicy::for_network`, the ONE place the founder set is read
/// (so the `localnet-checkpoint-signer` feature is handled once). `None` for a network with no founder key (LocalNet without the feature): no re-key
/// can ever verify there.
fn founder_set(network: tari_common::configuration::Network) -> Result<Option<FounderKeySet>, FoundationStoreError> {
    let policy = crate::consensus::checkpoints::CheckpointPolicy::for_network(network)
        .map_err(|e| TermError::Malformed(format!("the founder checkpoint policy: {e}")))?;
    if policy.keys().is_empty() {
        return Ok(None);
    }
    let threshold = u32::try_from(policy.threshold()).map_err(|_| TermError::Malformed("the founder threshold does not fit a u32".into()))?;
    Ok(Some(FounderKeySet::new(policy.keys().to_vec(), threshold)?))
}

fn mismatch(e: RekeyError, city: u32) -> TermError {
    match e {
        RekeyError::RevisionNotNext { latest, got } => TermError::RekeyRevisionNotNext { city, latest, got },
        RekeyError::EpochOverflow => TermError::Overflow,
    }
}

impl FoundationAccount {
    fn rekey_record_in(&self, pending: &Pending, city: u32) -> Result<Option<StoredKeyRecord>, FoundationStoreError> {
        match self.term_get(pending, &record_key(city))? {
            None => Ok(None),
            Some(row) => decode_record(city, &row).map(Some),
        }
    }

    /// **The city's key record**, `None` for a city never re-keyed: one row read. The resolver (`term_resolver`) and, through it, the key table, the
    /// award store and the counters all read a city's key from here, so they can never disagree.
    pub fn rekey_record(&self, city: u32) -> Result<Option<StoredKeyRecord>, FoundationStoreError> {
        self.rekey_record_in(&Pending::default(), city)
    }

    /// The city a re-key ever gave `key` to (`None`: no re-key ever named it). One row read.
    pub fn rekey_key_city(&self, key: &[u8; 32]) -> Result<Option<u32>, FoundationStoreError> {
        match self.store.get(&named_key(key))? {
            None => Ok(None),
            Some(row) => {
                let city: [u8; 4] = row.try_into().map_err(|_| TermError::Malformed("a named-key row was not 4 bytes".into()))?;
                Ok(Some(u32::from_be_bytes(city)))
            },
        }
    }

    /// Every key any re-key ever named, ascending by key: the set a term decision's ADDITION may not take (`term_reserved_keys`). A row that is
    /// malformed is an error, never skipped. Bounded by the re-keys the Foundation ever paid for.
    pub fn rekey_named_keys(&self) -> Result<Vec<[u8; 32]>, FoundationStoreError> {
        let mut out = Vec::new();
        let mut from = vec![NAMED_KEY];
        while let Some((key, _)) = self.store.seek_prefix(&[NAMED_KEY], &from)? {
            let k: [u8; 32] = key
                .get(1..)
                .and_then(|k| k.try_into().ok())
                .ok_or_else(|| TermError::Malformed("a named-key row's key is not 33 bytes".into()))?;
            out.push(k);
            from = key;
            from.push(0);
        }
        Ok(out)
    }

    /// **Applies one re-key batch to `pending`** (Story 16.24), or refuses it by name having written nothing durable (`pending` is the block's, dropped on
    /// any refusal). The order: the epoch window; then the Foundation half, the founder half and the two-roles rule (pure functions of the
    /// batch, judged before any store read: Heiko's F1, I-10); then per entry the roster and removal rules, the revision, the key's usability and
    /// distinctness; then the writes.
    pub(super) fn term_apply_rekey(
        &self,
        pending: &mut Pending,
        height: u64,
        epoch: u32,
        batch: &CityRekeyBatch,
        standing: StandingFn<'_>,
    ) -> Result<(), FoundationStoreError> {
        let w = self.written.as_ref().ok_or(FoundationStoreError::NotWritten)?;
        // The window (the state's: it needs the block's epoch). A batch is includable only at `not_after - REKEY_VALID_EPOCHS ..= not_after`.
        if batch.not_after_epoch < epoch {
            return Err(TermError::RekeyExpired { not_after_epoch: batch.not_after_epoch, epoch }.into());
        }
        if u64::from(batch.not_after_epoch) > u64::from(epoch) + u64::from(phase1_math::REKEY_VALID_EPOCHS) {
            return Err(TermError::RekeyTooEarly { not_after_epoch: batch.not_after_epoch, epoch }.into());
        }
        // F1 (Heiko, I-10): the two signature sets and the two-roles rule are a pure function of the batch, so they are judged RIGHT AFTER the window and
        // BEFORE anything is read from the store: a junk batch (a lane or relay submission needs form, not a key) is refused in one failed verify, not after
        // ~384 roster reads, decompressions and every decision chunk. Every refusal is still a block verdict; only the NAME of the refusal of a batch wrong in
        // two ways changes.
        let founder = founder_set(self.network)?;
        batch.check_both_halves(&self.genesis, &w.signers, founder.as_ref())?;
        // The keys a re-key may not take besides the genesis set and the rows (`0xA0`, read through `pending`, so a key an earlier batch of this block
        // named is seen): the signers of both roles and the keys an addition gave a city. A few, built once per batch.
        let mut reserved: HashSet<[u8; 32]> = w.signers.halves().collect();
        if let Some(f) = &founder {
            reserved.extend(f.halves());
        }
        // Through `pending`: a decision this block's own completing chunk finished already counts (Jean's J1).
        reserved.extend(self.term_added_before_in(pending, u32::MAX)?.into_iter().flat_map(|a| {
            let (ed, slh) = key_halves(&a.key);
            [*ed, *slh]
        }));
        let genesis_keys = genesis_key_set(self.network)?;
        let mut in_batch: HashSet<[u8; 32]> = HashSet::with_capacity(batch.entries.len());
        let mut staged: Vec<(u32, StoredKeyRecord)> = Vec::with_capacity(batch.entries.len());
        for e in &batch.entries {
            match standing(e.city, epoch).map_err(|why| TermError::Malformed(format!("the roster could not be read for city {}: {why}", e.city)))? {
                CityStanding::Live => {},
                CityStanding::NotOnRoster => return Err(TermError::RekeyCityNotOnRoster { city: e.city }.into()),
                CityStanding::NotYetAdmitted { admission_epoch } => {
                    return Err(TermError::CityNotYetAdmitted { city: e.city, admission_epoch, epoch }.into())
                },
                CityStanding::Removed => return Err(TermError::RekeyCityRemoved { city: e.city }.into()),
            }
            let current = self.rekey_record_in(pending, e.city)?;
            let record = CityKeyRecord::apply(current.as_ref().map(|c| &c.record), epoch, e.revision, e.new_key).map_err(|x| mismatch(x, e.city))?;
            if usable_hybrid_key(&e.new_key).is_err() {
                return Err(TermError::RekeyKeyUnusable { city: e.city }.into());
            }
            // Story 23.3 (D-844): distinct PER HALF: neither the Ed25519 half nor the SLH-DSA half may be a genesis key's, a reserved key's, another entry's of this
            // batch or one any re-key ever named.
            let (ed, slh) = key_halves(&e.new_key);
            let mut taken = in_batch.contains(ed) || in_batch.contains(slh);
            for h in [ed, slh] {
                // A store that cannot be read is this machine's fault, never "the key is free": the `?` returns it.
                taken |= genesis_keys.contains(h) || reserved.contains(h) || self.term_get(pending, &named_key(h))?.is_some();
            }
            if taken {
                return Err(TermError::RekeyKeyNotDistinct { city: e.city }.into());
            }
            in_batch.insert(*ed);
            in_batch.insert(*slh);
            staged.push((e.city, StoredKeyRecord { record, seal_height: height }));
        }
        for ((city, stored), e) in staged.into_iter().zip(&batch.entries) {
            pending.rows.insert(record_key(city), Some(encode_record(&stored)));
            let (ed, slh) = key_halves(&e.new_key);
            pending.rows.insert(named_key(ed), Some(city.to_be_bytes().to_vec()));
            pending.rows.insert(named_key(slh), Some(city.to_be_bytes().to_vec()));
        }
        Ok(())
    }
}

/// **Tests only:** writes a city's key record row straight into a store (the rewind and judging tests of the award store need a record without a signed batch).
#[cfg(test)]
pub(crate) fn put_record_for_test(store: &mut dyn crate::chain_storage::kv::KvStore, city: u32, stored: &StoredKeyRecord) {
    store.put(&record_key(city), &encode_record(stored)).expect("an in-memory put");
}

/// Story 26.2 (D-919, D-925): the rules of this file that the genesis manifest carries, each read from the constant itself.
pub(crate) fn genesis_values() -> Vec<(&'static str, String)> {
    vec![
        ("REKEY_FOUNDATION_DOMAIN", hex::encode(REKEY_FOUNDATION_DOMAIN)),
        ("REKEY_FOUNDER_DOMAIN", hex::encode(REKEY_FOUNDER_DOMAIN)),
        ("TAG_REKEY", TAG_REKEY.to_string()),
        ("REKEY_ENTRY_WIRE", REKEY_ENTRY_WIRE.to_string()),
        ("REKEY_FIXED_WIRE", REKEY_FIXED_WIRE.to_string()),
        ("FOUNDER_SIGNATURE_WIRE_BYTES", FOUNDER_SIGNATURE_WIRE_BYTES.to_string()),
    ]
}

#[cfg(test)]
mod tests;
