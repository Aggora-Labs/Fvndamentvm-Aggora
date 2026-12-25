// Copyright 2026. The AggoraCoin Project
//
// Story 5.2: **registering an award** (`design.md` §6.1a, §6.4, §5.2a; D-45 items 1-3; D-47; D-52). The social layer signs
// one `Award { code, city, total, schedule, C, expiry }` with the city's own key (Story 5.1a) and the worker's wallet
// carries it to the chain. The chain verifies ONE signature, against `city_key[city]` for the award's own city, and records
// the award keyed by `C`. Registering is also the claim: the total is encumbered under §5.2a's monthly cap by
// `CityCounters::claim` (Story 5.5), called here and never restated. The rules are `phase1_math::AwardRegistry`'s (NFR4);
// this module supplies the encoding, the signature scheme and the storage, and a test cross-checks the outcomes.
//
// * **ONE table, in the block's ONE atomic batch** (`design.md` §5.2z). Every write goes through the `KvStore` it is handed,
//   which Story 2.6b makes a staged table. Awards are rows keyed `0x00 || C`; the per-height before-image journal (the
//   reorg undo) is `0x01 || height`; the tip height is `0xFF`. Like the city journal, a block that registers nothing still
//   writes its (empty) journal record, so a missing record is unambiguously a bug and the table is aligned with the chain.
// * **The digest covers every field** (`AwardTerms::digest`): omit `total` and an award can be inflated, omit `city` and it can
//   be redirected, omit `C` and any chain pays it, omit `schedule` and the tranches change. The encoding is fixed-width with a
//   length prefix on the schedule, under its own domain tag (an award is not a cancellation, `design.md` §6.4 H-1).
// * ⛔ **No `recipient` in the SIGNED award** (I-3 / N-1): the payee binds at the first sync, to the wallet that presents `k1`.
//   Story 5.3 stores it beside the award's progress (`ChainState`), not in anything the city signed.
// * **Story 5.3, the stages** (`sync`, `release`): the chain's rules are `phase1_math::check_sync` / `check_release` (NFR4) and
//   this module supplies the storage and the node's one Poseidon2 handle. A release is ONE hash and no signature (N-2); the
//   store keeps only the last verified link and the bound payee. Every write goes through the same `KvStore`, so it is in
//   the block's one atomic batch, with the same before-image journal as a registration.
// * **Story 9.1 (D-129, D-130): lazy expiry, the pruning index and the journal's retention.** Two index families sit beside the rows
//   in the SAME table (so the same atomic batch and the same undo): `0x02 || city || expiry || C` for a live award and `0x03 || ...`
//   for a settled one. A block that CREDITS a city, or carries an item of its own for it (a "touch", `mechanisms.md` §5 item 10; Story 9.8, D-132 option 1), prunes up to `MAX_PRUNE_PER_BLOCK` rows
//   of the touched cities, VOIDED awards first (Story 17.13: a revision-ordered index `0x07` of live awards lets the prune reach a voided award behind a newer, earlier-expiring one), then oldest expiry first, each to a 32-byte tombstone of `C` (so `C` cannot be re-registered while it lives; Story 9.6 drops it once its expiry has passed, `drop_tombstones`): an expired,
//   unsettled award first disencumbers its remainder, so it stops counting against the cap. There is no sweep. The undo journal is
//   evicted past the rewind floor (`from_store_retaining`), so an item leaves no permanent journal bytes.
// * ⛔ **No network, no judge registry.** Validity is a pure function of the award's bytes, the key table and the counters
//   (N-2, D-8, D-45).
// * **I-10 (D-52):** the schedule is capped at `phase1_math::MAX_CHECKPOINTS`, so one signed award cannot make a node store or
//   walk an unbounded hash chain. The state grows with real awards, each at most `MAX_RECORD_BYTES`.
use phase1_math::{Award, AwardTerms, CancelTerms, ChainState, MAX_CHECKPOINTS};
use sha2::{Digest, Sha256};

use crate::chain_storage::{
    city_counters::{CityCounters, CityError},
    authority_sig::{HybridSecret, HybridStrict},
    city_keys::{ed25519_public_of, CityKeys, Ed25519Strict, CITY_SIGNATURE_BYTES, K1_SIGNATURE_BYTES},
    kv::{KvStore, StoreError},
    poseidon2::{Field, Poseidon2},
};

/// The domain tag of an award's signed digest. A cancellation (Story 5.7) takes a different one: `CANCEL_DIGEST_TAG`.
pub const AWARD_DIGEST_TAG: &[u8] = b"AGC/v1/award";
/// Story 5.7: the domain tag of a cancellation's signed digest. ⛔ Distinct from `AWARD_DIGEST_TAG` (and fixed-width after it), so
/// a signature over an award is never a cancellation and a cancellation is never an award (`design.md` §6.4 H-1).
pub const CANCEL_DIGEST_TAG: &[u8] = b"AGC/v1/cancel";

const AWARD_PREFIX: u8 = 0x00;
const JOURNAL_PREFIX: u8 = 0x01;
/// Story 9.1: the index of LIVE (unsettled) awards, `0x02 || city (4, BE) || expiry (4, BE) || C`, in expiry order.
const LIVE_INDEX_PREFIX: u8 = 0x02;
/// Story 9.1: the index of SETTLED awards (fully paid or cancelled) not yet pruned, same layout.
const SETTLED_INDEX_PREFIX: u8 = 0x03;
/// Story 9.6 (D-134 (b)), keyed by city since Story 17.12: the index of TOMBSTONES, `0x05 || expiry (4, BE) || city (4, BE) || C`, in drop order
/// (oldest expiry first, ties by city then `C`). Written in the same journaled batch as the tombstone and removed with it. The value is one
/// byte; the tombstone row itself stays `C` (32 B).
const TOMBSTONE_INDEX_PREFIX: u8 = 0x05;
/// The width of a tombstone index key: prefix 1 + expiry 4 + city 4 + `C` 32.
const TOMBSTONE_INDEX_KEY_BYTES: usize = 1 + 4 + 4 + 32;
/// **Story 17.12 (D-829 A1): the award row key is `0x00 || city (4, BE) || C`** (37 bytes): an award's identity is the pair.
const AWARD_KEY_BYTES: usize = 1 + 4 + 32;
/// **Story 17.12: the `C` index, `0x06 || C || city (4, BE)`** (37 bytes, value one byte), one entry per LIVE award row (the prune removes it, so a tombstone costs none), written and removed
/// with the row. The stage items name an award by `C` alone (the wire is unchanged), so this is how a sync or a release finds the cities that hold
/// a row under that `C`: ONE in every honest case, and more only where another city's key registered a victim's `C` (a squat, which can never sync).
const C_INDEX_PREFIX: u8 = 0x06;
/// **Story 17.13 (DR-12): the REVISION index of LIVE awards, `0x07 || city (4, BE) || key_revision (4, BE) || expiry (4, BE) || C`** (45 bytes, value
/// one byte), written and removed in the same journaled batch as the live-index entry it mirrors (`0x02`): one entry per LIVE (unsettled) award and
/// none for a settled or pruned one. Revisions sort ascending, so the awards a re-key voids (`key_revision` below the revision in force) are the FIRST
/// entries of a city's stream, whatever their expiry: the prune reaches them with one seek though a newer, earlier-expiring award hides them in the
/// live index. ⛔ Node-private state beside the rows, like `0x02` and `0x03`: hashed into no root, digest or pruned record, and no wire byte.
const REV_INDEX_PREFIX: u8 = 0x07;
/// The width of a revision-index key: prefix 1 + city 4 + revision 4 + expiry 4 + `C` 32.
const REV_INDEX_KEY_BYTES: usize = 1 + 4 + 4 + 4 + 32;
const META_TIP_HEIGHT: [u8; 1] = [0xFF];
/// Story 2.19: how many releases have ever been made on this chain (a `u64`, big-endian), one row. Each release appends one note leaf, so
/// `AgcChainState::check_aligned` adds it to the leaves the tree must hold. Written through [`AwardStore::write`], so it is journaled and
/// a rewind restores it (an absent row is zero, and a rewind to before the first release deletes the row: the table is byte for byte
/// what it was).
const RELEASE_COUNT_KEY: [u8; 1] = [0x04];
/// A pruned award's row: exactly its `C` (32 bytes), shorter than any stored award (`MIN_RECORD_BYTES`), so the two cannot be confused.
const TOMBSTONE_BYTES: usize = 32;
/// The shortest a stored award can be (an empty schedule is refused by `validate_shape`, but the decode's own floor is this).
const MIN_RECORD_BYTES: usize = 32 + 4 + 16 + 4 + 32 + 1;
const _: () = assert!(TOMBSTONE_BYTES < MIN_RECORD_BYTES);

/// The largest a stored award can be: `code` 32 (D-59) + city 4 + total 16 + expiry 4 + `C` 32 + schedule length 1 + 2 per checkpoint, then the
/// award's progress (2) + released (16) + encumbered (16) + the chain state (Story 5.3: a bound flag 1 + payee 32 + last
/// verified link 32) + the key revision (Story 16.24: 4) + settled (1).
pub const MAX_RECORD_BYTES: usize = 32 + 4 + 16 + 4 + 32 + 1 + 2 * MAX_CHECKPOINTS + 2 + 16 + 16 + CHAIN_BYTES + KEY_REVISION_BYTES + 1;

/// **Story 16.24 (D-812): the city key revision in force when the award was registered**, stored beside it (state only: not signed, not on the wire).
/// An award is VOIDED once a higher revision is in force (`phase1_math::rekey::voided`). It sits just before the settled flag, so the record still ends
/// in that flag.
const KEY_REVISION_BYTES: usize = 4;

/// The chain state's fixed width in a record: one state, one encoding (an unbound award carries 65 zero bytes).
/// Story 9.12: the chain state's bytes: flag, payee, last link, and the 8-byte height of the first sync.
const CHAIN_BYTES: usize = 1 + 32 + 32 + 8;

#[derive(Debug, thiserror::Error)]
pub enum AwardError {
    /// A rule of the model refused the award. Nothing was written.
    #[error("award rejected: {0}")]
    Rule(&'static str),
    #[error("city counters: {0}")]
    Cities(#[from] CityError),
    #[error("register called with no open block; call begin_block first")]
    NoOpenBlock,
    #[error("a block is already open")]
    BlockAlreadyOpen,
    #[error("begin_block({got}) is not sequential after the current tip ({expected})")]
    NonSequentialHeight { expected: u64, got: u64 },
    #[error("rollback_to called before any block was ever committed")]
    NoHistory,
    #[error("rollback_to({0}) is at or after the current tip; that is not a rollback")]
    CannotRollForward(u64),
    #[error("no journal record for height {0} (a bug or a corrupt store)")]
    MissingJournalRecord(u64),
    #[error("a stored award is corrupt: {0}")]
    Corrupt(&'static str),
    #[error("storage error: {0}")]
    Store(#[from] StoreError),
}

/// One award as signed: the terms and the one signature. ⭐ Story 23.3 (D-844): the signature is the 7,920-byte HYBRID one (`ed25519_sig ‖ slh_sig`,
/// `mechanisms.md` §1.5), over the same digest as before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedAward {
    pub terms: AwardTerms,
    pub signature: [u8; CITY_SIGNATURE_BYTES],
}

impl SignedAward {
    /// **Story 16.7: the award `terms` signed by a city's key (`secret`) over [`AwardDigest::digest`] for the chain `genesis`** and no other bytes.
    /// The tool that calls this builds no preimage. Whether `secret` is the city's own key is for the verifier (the node's table) to say.
    /// ⭐ Story 23.3: the secrets are both halves' (`HybridSecret`); the signature is hedged.
    pub fn sign(terms: AwardTerms, genesis: &[u8; 32], secret: &HybridSecret) -> Self {
        let signature = secret.sign(&terms.digest(genesis));
        SignedAward { terms, signature }
    }

    /// **Story 16.7: whether the city-key table `keys` (the genesis rows) would accept this award's signature** on the chain `genesis`: the table's key
    /// for the city, checked by [`verify_under_key`](Self::verify_under_key). A city off the table verifies nothing.
    pub fn verify(&self, keys: &crate::chain_storage::city_keys::CityKeySet, genesis: &[u8; 32]) -> bool {
        keys.get(self.terms.city).is_some_and(|key| self.verify_under_key(key, genesis))
    }

    /// **Story 16.7: whether `key` (one city's public key) verifies this award's signature** on the chain `genesis`, under the node's own scheme
    /// (`HybridStrict`, Story 23.3) and over the verifier's own digest. For a tool that holds one key and not the whole table.
    pub fn verify_under_key(&self, key: &phase1_math::CityPublicKey, genesis: &[u8; 32]) -> bool {
        <HybridStrict as phase1_math::SignatureScheme<phase1_math::CityPublicKey>>::verify(key, &self.terms.digest(genesis), &self.signature)
    }
}

impl SignedCancel {
    /// **Story 16.7: the cancellation `terms` signed by a city's key over [`CancelDigest::digest`]** for the chain `genesis`. See [`SignedAward::sign`].
    pub fn sign(terms: CancelTerms, genesis: &[u8; 32], secret: &HybridSecret) -> Self {
        let signature = secret.sign(&terms.digest(genesis));
        SignedCancel { terms, signature }
    }

    /// **Story 16.7: whether the city-key table `keys` would accept this cancellation's signature** on the chain `genesis`.
    pub fn verify(&self, keys: &crate::chain_storage::city_keys::CityKeySet, genesis: &[u8; 32]) -> bool {
        keys.get(self.terms.city).is_some_and(|key| self.verify_under_key(key, genesis))
    }

    /// **Story 16.7: whether `key` verifies this cancellation's signature** on the chain `genesis`. See [`SignedAward::verify_under_key`].
    pub fn verify_under_key(&self, key: &phase1_math::CityPublicKey, genesis: &[u8; 32]) -> bool {
        <HybridStrict as phase1_math::SignatureScheme<phase1_math::CityPublicKey>>::verify(key, &self.terms.digest(genesis), &self.signature)
    }
}

/// The canonical bytes of an award's terms, and the digest the city's key signs. **D-212: both are bound to the chain**, so a
/// signature made for one chain verifies on no other (`genesis` is the AGC genesis hash of the chain being signed for or verified on).
pub trait AwardDigest {
    /// `P(AWARD_DIGEST_TAG) || code (32) || city (4) || total (16) || expiry (4) || C (32) || n (2) || schedule (2 each)`, big-endian,
    /// `P` being `phase1_math::chain_prefix` (64 bytes: tag, `genesis`, zeros). The schedule's length is a `u16`, so the encoding is
    /// injective for any schedule a `Vec<u16>` of this size can hold. ⛔ Every field of the award is in it.
    fn canonical_bytes(&self, genesis: &[u8; 32]) -> Vec<u8>;
    /// SHA-256 of `canonical_bytes`: the 32 bytes that are signed. Hashes the prefix block once per process (`chain_binding`).
    fn digest(&self, genesis: &[u8; 32]) -> [u8; 32];
}

const _: () = assert!(AWARD_DIGEST_TAG.len() <= phase1_math::CHAIN_TAG_MAX_BYTES);
const _: () = assert!(CANCEL_DIGEST_TAG.len() <= phase1_math::CHAIN_TAG_MAX_BYTES);

/// The award's fields after the chain prefix.
fn award_body(t: &AwardTerms) -> Vec<u8> {
    let mut m = Vec::with_capacity(32 + 4 + 16 + 4 + 32 + 2 + 2 * t.schedule.len());
    m.extend_from_slice(&t.code);
    m.extend_from_slice(&t.city.to_be_bytes());
    m.extend_from_slice(&t.total.to_be_bytes());
    m.extend_from_slice(&t.expiry_epoch.to_be_bytes());
    m.extend_from_slice(&t.commitment);
    // Two bytes of length, never truncated: a schedule of 65,536 or more would be refused by the cap before any
    // signature is checked, but the digest stays injective for every length it is asked about (saturation, not wrap).
    m.extend_from_slice(&u16::try_from(t.schedule.len()).unwrap_or(u16::MAX).to_be_bytes());
    for bps in &t.schedule {
        m.extend_from_slice(&bps.to_be_bytes());
    }
    m
}

impl AwardDigest for AwardTerms {
    fn canonical_bytes(&self, genesis: &[u8; 32]) -> Vec<u8> {
        let mut m = phase1_math::chain_prefix(AWARD_DIGEST_TAG, genesis).to_vec();
        m.extend_from_slice(&award_body(self));
        m
    }

    fn digest(&self, genesis: &[u8; 32]) -> [u8; 32] {
        let mut h = super::chain_binding::prefixed_hasher(AWARD_DIGEST_TAG, genesis);
        h.update(award_body(self));
        h.finalize().into()
    }
}

/// Story 5.7: one cancellation as signed: the terms and the one signature, by the key stored for `terms.city`. ⭐ Story 23.3 (D-844): the 7,920-byte hybrid signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedCancel {
    pub terms: CancelTerms,
    pub signature: [u8; CITY_SIGNATURE_BYTES],
}

/// The canonical bytes of a cancellation, and the digest the city's key signs (chain-bound, D-212).
pub trait CancelDigest {
    /// `P(CANCEL_DIGEST_TAG) || code (32) || city (4) || C (32)`, big-endian, fixed width. ⛔ Every field is in it: omit `city` and
    /// it can be replayed onto another city's award, omit `C` and onto another award sharing the `code`.
    fn canonical_bytes(&self, genesis: &[u8; 32]) -> Vec<u8>;
    /// SHA-256 of `canonical_bytes`: the 32 bytes that are signed.
    fn digest(&self, genesis: &[u8; 32]) -> [u8; 32];
}

/// The cancellation's fields after the chain prefix.
fn cancel_body(t: &CancelTerms) -> Vec<u8> {
    let mut m = Vec::with_capacity(32 + 4 + 32);
    m.extend_from_slice(&t.code);
    m.extend_from_slice(&t.city.to_be_bytes());
    m.extend_from_slice(&t.commitment);
    m
}

impl CancelDigest for CancelTerms {
    fn canonical_bytes(&self, genesis: &[u8; 32]) -> Vec<u8> {
        let mut m = phase1_math::chain_prefix(CANCEL_DIGEST_TAG, genesis).to_vec();
        m.extend_from_slice(&cancel_body(self));
        m
    }

    fn digest(&self, genesis: &[u8; 32]) -> [u8; 32] {
        let mut h = super::chain_binding::prefixed_hasher(CANCEL_DIGEST_TAG, genesis);
        h.update(cancel_body(self));
        h.finalize().into()
    }
}

/// The domain tag of [`AwardStore::public_table`]'s digest.
pub const AWARD_TABLE_DIGEST_TAG: &[u8] = b"AGC/v1/award-table-digest";

/// **Story 9.3:** the award table as a node reports it: counts and a digest. No payee, no link (see [`AwardStore::public_table`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AwardTable {
    /// Registered awards not yet settled.
    pub live: u64,
    /// Settled awards not yet pruned to a tombstone.
    pub settled: u64,
    /// Tombstones (a pruned award's `C`, kept so it is never re-used).
    pub tombstones: u64,
    /// Releases ever made on this chain.
    pub releases_made: u64,
    pub digest: [u8; 32],
}

/// What a `C` names in the table.
enum Slot {
    Missing,
    /// A 32-byte tombstone: the award was pruned (settled or expired) and its `C` is spent forever.
    Pruned,
    /// The decoded award.
    Live(StoredAward),
}

/// An award as the store keeps it: what was signed, and the model's `Award` with its progress and encumbrance.
#[derive(Clone, Debug)]
pub struct StoredAward {
    pub terms: AwardTerms,
    pub award: Award,
    /// Story 5.3: the bound payee (`None` until the first sync) and the last verified link.
    pub chain: ChainState,
    /// **Story 16.24: the city key revision in force at registration** (0 = the genesis or added key). The void judges the award by it.
    pub key_revision: u32,
}

/// What a release pays: the tranche, to the payee bound at the first sync and to no one else, and (Story 5.4) the part of it
/// consensus MINTS: `due` less what the city's collected demurrage covers (D-52), recorded in the city's `minted` counter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Released {
    pub payee: Field,
    pub due: u128,
    pub mint: u128,
}

impl StoredAward {
    fn encode(&self) -> Vec<u8> {
        let t = &self.terms;
        let a = &self.award;
        let mut out = Vec::with_capacity(MAX_RECORD_BYTES);
        out.extend_from_slice(&t.code);
        out.extend_from_slice(&t.city.to_be_bytes());
        out.extend_from_slice(&t.total.to_be_bytes());
        out.extend_from_slice(&t.expiry_epoch.to_be_bytes());
        out.extend_from_slice(&t.commitment);
        out.push(u8::try_from(t.schedule.len()).expect("a stored schedule is at most MAX_CHECKPOINTS long: it passed validate_shape"));
        for bps in &t.schedule {
            out.extend_from_slice(&bps.to_be_bytes());
        }
        out.extend_from_slice(&a.progress_bps.to_be_bytes());
        out.extend_from_slice(&a.released.to_be_bytes());
        out.extend_from_slice(&a.encumbered.to_be_bytes());
        match self.chain.payee {
            Some(payee) => {
                // Story 9.7: 1 = bound, `last_link` is still `K1`; 2 = bound, `last_link` is a hash-chain link (`k2`, ...).
                out.push(if self.chain.linked { 2 } else { 1 });
                out.extend_from_slice(&payee);
            },
            None => {
                out.push(0);
                out.extend_from_slice(&[0u8; 32]);
            },
        }
        out.extend_from_slice(&self.chain.last_link);
        out.extend_from_slice(&self.chain.sync_height.to_be_bytes());
        out.extend_from_slice(&self.key_revision.to_be_bytes());
        out.push(u8::from(a.settled));
        out
    }

    fn decode(b: &[u8]) -> Result<Self, AwardError> {
        let bad = AwardError::Corrupt;
        if b.len() < MIN_RECORD_BYTES {
            return Err(bad("too short"));
        }
        let code: [u8; 32] = b[0..32].try_into().expect("32");
        let b0 = 32;
        let city = u32::from_be_bytes(b[b0..b0 + 4].try_into().expect("4"));
        let total = u128::from_be_bytes(b[b0 + 4..b0 + 20].try_into().expect("16"));
        let expiry_epoch = u32::from_be_bytes(b[b0 + 20..b0 + 24].try_into().expect("4"));
        let commitment: [u8; 32] = b[b0 + 24..b0 + 56].try_into().expect("32");
        let n = usize::from(b[b0 + 56]);
        let sched = b0 + 57;
        if n > MAX_CHECKPOINTS || b.len() != sched + 2 * n + 2 + 16 + 16 + CHAIN_BYTES + KEY_REVISION_BYTES + 1 {
            return Err(bad("wrong length for its schedule"));
        }
        let schedule = b[sched..sched + 2 * n]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        let r = &b[sched + 2 * n..];
        let c0 = 34;
        let payee_bytes: [u8; 32] = r[c0 + 1..c0 + 33].try_into().expect("32");
        let last_link: [u8; 32] = r[c0 + 33..c0 + 65].try_into().expect("32");
        let sync_height = u64::from_be_bytes(r[c0 + 65..c0 + 73].try_into().expect("8"));
        let payee = match r[c0] {
            0 if payee_bytes == [0u8; 32] && last_link == [0u8; 32] && sync_height == 0 => None,
            0 => return Err(bad("an unbound award carries a payee or a link")),
            // ⚠️ A bound award's last link MAY be all zero: the social layer picks the final link `k(n+1)`, and `0` is a
            // canonical field element that no consensus rule refuses. A storage-only rule here would make the record of a
            // validly settled award unreadable (every later read `Corrupt`), so the flag alone says "bound".
            1 | 2 => Some(payee_bytes),
            _ => return Err(bad("invalid payee flag")),
        };
        let linked = r[c0] == 2;
        let key_revision = u32::from_be_bytes(r[c0 + CHAIN_BYTES..c0 + CHAIN_BYTES + KEY_REVISION_BYTES].try_into().expect("4"));
        let settled = match r[c0 + CHAIN_BYTES + KEY_REVISION_BYTES] {
            0 => false,
            1 => true,
            _ => return Err(bad("invalid settled flag")),
        };
        let terms = AwardTerms { code, city, total, schedule, commitment, expiry_epoch };
        terms.validate_shape().map_err(|_| bad("terms fail the shape rules"))?;
        Ok(StoredAward {
            terms,
            chain: ChainState { payee, last_link, linked, sync_height },
            key_revision,
            award: Award {
                total,
                progress_bps: u16::from_be_bytes(r[0..2].try_into().expect("2")),
                released: u128::from_be_bytes(r[2..18].try_into().expect("16")),
                expiry_epoch,
                encumbered: u128::from_be_bytes(r[18..34].try_into().expect("16")),
                settled,
            },
        })
    }
}

/// **Story 16.24 (D-812 items 5 and 6): what an item on an award is refused for, by name, because of its city's key.** The strings are named so a test, a
/// log and a watcher can tell the two refusals apart; the prefix is the operation's, as the other rule refusals have it.
#[derive(Clone, Copy)]
enum Op {
    Award,
    Sync,
    Release,
    Cancel,
}

impl Op {
    fn being_replaced(self) -> &'static str {
        match self {
            Op::Award => "award: CityKeyBeingReplaced: the city's key is being replaced (a re-key is sealed and not yet in force): it registers no new award",
            Op::Sync => "sync: CityKeyBeingReplaced: the city's key is being replaced (a re-key is sealed and not yet in force): no sync under it moves",
            Op::Release => "release: CityKeyBeingReplaced: the city's key is being replaced (a re-key is sealed and not yet in force): no release under it moves",
            Op::Cancel => "cancel: CityKeyBeingReplaced: the city's key is being replaced (a re-key is sealed and not yet in force): no cancellation under it moves",
        }
    }

    fn voided(self) -> &'static str {
        match self {
            Op::Award => "award: AwardVoided",
            Op::Sync => "sync: AwardVoided: the old city key signed this award and a re-key has taken effect: it is void and waits to be pruned",
            Op::Release => "release: AwardVoided: the old city key signed this award and a re-key has taken effect: it is void and waits to be pruned",
            Op::Cancel => "cancel: AwardVoided: the old city key signed this award and a re-key has taken effect: it is void and waits to be pruned",
        }
    }
}

/// **The freeze and the void, for an item on a stored award** (`mechanisms.md` §5 item 11): while the city's re-key is PENDING nothing moves on its awards
/// (`CityKeyBeingReplaced`), and once a higher key revision than the award was registered under is in force the award is VOIDED (`AwardVoided`).
fn check_key_state(cities: &CityCounters, stored: &StoredAward, epoch: u32, op: Op) -> Result<(), AwardError> {
    let status = cities.key_status(stored.terms.city, epoch)?;
    if status.pending {
        return Err(AwardError::Rule(op.being_replaced()));
    }
    if phase1_math::rekey::voided(stored.key_revision, status.revision) {
        return Err(AwardError::Rule(op.voided()));
    }
    Ok(())
}

fn award_key(city: u32, c: &[u8; 32]) -> [u8; AWARD_KEY_BYTES] {
    let mut k = [0u8; AWARD_KEY_BYTES];
    k[0] = AWARD_PREFIX;
    k[1..5].copy_from_slice(&city.to_be_bytes());
    k[5..].copy_from_slice(c);
    k
}

fn c_index_key(c: &[u8; 32], city: u32) -> Vec<u8> {
    let mut k = Vec::with_capacity(AWARD_KEY_BYTES);
    k.push(C_INDEX_PREFIX);
    k.extend_from_slice(c);
    k.extend_from_slice(&city.to_be_bytes());
    k
}

fn index_key(prefix: u8, city: u32, expiry: u32, c: &[u8; 32]) -> Vec<u8> {
    let mut k = Vec::with_capacity(41);
    k.push(prefix);
    k.extend_from_slice(&city.to_be_bytes());
    k.extend_from_slice(&expiry.to_be_bytes());
    k.extend_from_slice(c);
    k
}

fn rev_index_key(city: u32, revision: u32, expiry: u32, c: &[u8; 32]) -> Vec<u8> {
    let mut k = Vec::with_capacity(REV_INDEX_KEY_BYTES);
    k.push(REV_INDEX_PREFIX);
    k.extend_from_slice(&city.to_be_bytes());
    k.extend_from_slice(&revision.to_be_bytes());
    k.extend_from_slice(&expiry.to_be_bytes());
    k.extend_from_slice(c);
    k
}

fn tombstone_index_key(expiry: u32, city: u32, c: &[u8; 32]) -> Vec<u8> {
    let mut k = Vec::with_capacity(TOMBSTONE_INDEX_KEY_BYTES);
    k.push(TOMBSTONE_INDEX_PREFIX);
    k.extend_from_slice(&expiry.to_be_bytes());
    k.extend_from_slice(&city.to_be_bytes());
    k.extend_from_slice(c);
    k
}

fn journal_key(h: u64) -> [u8; 9] {
    let mut k = [0u8; 9];
    k[0] = JOURNAL_PREFIX;
    k[1..].copy_from_slice(&h.to_be_bytes());
    k
}

/// A before-image: a key of the table (an award row or an index entry) as it was before the block (`None` = absent).
type BeforeImage = Vec<(Vec<u8>, Option<Vec<u8>>)>;

fn ser_journal(j: &BeforeImage) -> Vec<u8> {
    let mut out = (j.len() as u32).to_be_bytes().to_vec();
    for (c, before) in j {
        out.extend_from_slice(&(c.len() as u16).to_be_bytes());
        out.extend_from_slice(c);
        match before {
            None => out.push(0),
            Some(v) => {
                out.push(1);
                out.extend_from_slice(&(v.len() as u32).to_be_bytes());
                out.extend_from_slice(v);
            },
        }
    }
    out
}

fn de_journal(b: &[u8]) -> Result<BeforeImage, AwardError> {
    let bad = || AwardError::Corrupt("journal record");
    let mut p = 0usize;
    let take = |p: &mut usize, n: usize| -> Result<&[u8], AwardError> {
        let end = p.checked_add(n).ok_or_else(bad)?;
        let s = b.get(*p..end).ok_or_else(bad)?;
        *p = end;
        Ok(s)
    };
    let n = u32::from_be_bytes(take(&mut p, 4)?.try_into().expect("4")) as usize;
    let mut out = Vec::new();
    for _ in 0..n {
        if p >= b.len() {
            return Err(bad()); // a count the bytes cannot back is refused before it allocates
        }
        let klen = u16::from_be_bytes(take(&mut p, 2)?.try_into().expect("2")) as usize;
        // Every key this table journals is an award row or a `C` index entry (37 bytes), a live/settled index entry or a tombstone index entry (41), a revision index entry (45, Story 17.13) or the release counter (1): anything else is corrupt.
        if klen != AWARD_KEY_BYTES && klen != 41 && klen != TOMBSTONE_INDEX_KEY_BYTES && klen != REV_INDEX_KEY_BYTES && klen != RELEASE_COUNT_KEY.len() {
            return Err(bad());
        }
        let c: Vec<u8> = take(&mut p, klen)?.to_vec();
        if klen == RELEASE_COUNT_KEY.len() && c != RELEASE_COUNT_KEY {
            return Err(bad()); // the one 1-byte key this table journals is the release counter (never META_TIP_HEIGHT)
        }
        let before = match take(&mut p, 1)?[0] {
            0 => None,
            1 => {
                let len = u32::from_be_bytes(take(&mut p, 4)?.try_into().expect("4")) as usize;
                Some(take(&mut p, len)?.to_vec())
            },
            _ => return Err(bad()),
        };
        out.push((c, before));
    }
    if p != b.len() {
        return Err(bad());
    }
    Ok(out)
}

/// The award store: `C -> award`, with a per-height undo journal, over one table.
pub struct AwardStore {
    store: Box<dyn KvStore>,
    tip_height: Option<u64>,
    open_height: Option<u64>,
    /// Story 9.1: how many heights of undo journal to keep behind the tip (`None`: all of them).
    retain: Option<u64>,
    /// The before-image of every write of this open block, in order (a key written twice is journaled twice; `rollback_to`
    /// replays them newest first, so the oldest image wins).
    pending: BeforeImage,
    /// **Story 9.12 (D-204 P-2):** how many blocks a first release waits after its sync
    /// (`ConsensusConstants::agc_first_release_depth(network)`), set once at open by `AgcChainState`. Zero (no wait) only for a store
    /// built bare, as the unit tests do; every state a node serves sets it.
    first_release_depth: u64,
    /// **D-212 (Story 12.1): the AGC genesis hash `G` of the chain this store belongs to**, the one every award, cancellation and first
    /// sync signature is bound to. Set once at open by `AgcChainState` (`set_chain_genesis`); the all-zero default exists only for a
    /// store built bare by a unit test, where signer and verifier agree on it.
    chain_genesis: [u8; 32],
}

impl AwardStore {
    /// D-212: sets the genesis hash of this store's chain (see the field).
    pub fn set_chain_genesis(&mut self, genesis: [u8; 32]) {
        self.chain_genesis = genesis;
    }

    /// The genesis hash this store verifies signatures against.
    pub fn chain_genesis(&self) -> &[u8; 32] {
        &self.chain_genesis
    }

    /// Story 9.12: sets the first-release depth of this store's network (see the field).
    pub fn set_first_release_depth(&mut self, depth: u64) {
        self.first_release_depth = depth;
    }

    /// The first-release depth this store enforces.
    pub fn first_release_depth(&self) -> u64 {
        self.first_release_depth
    }

    pub fn from_store(store: Box<dyn KvStore>) -> Result<Self, AwardError> {
        let tip_height = match store.get(&META_TIP_HEIGHT)? {
            Some(b) => Some(u64::from_be_bytes(
                b.try_into().map_err(|_| AwardError::Corrupt("tip height was not 8 bytes"))?,
            )),
            None => None,
        };
        Ok(AwardStore { store, tip_height, open_height: None, retain: None, pending: Vec::new(), first_release_depth: 0, chain_genesis: [0u8; 32] })
    }

    /// **Story 9.1 (D-130 §3 gap 1):** the store, evicting the undo journal record of every height more than `retain` behind the
    /// tip as each block commits, so no award leaves permanent journal bytes. `retain` is the root window's retention
    /// (`ROOT_WINDOW_LEN + MAX_REWIND_DEPTH`), so the awards never need a record the rewind floor already refused.
    pub fn from_store_retaining(store: Box<dyn KvStore>, retain: u64) -> Result<Self, AwardError> {
        let mut s = Self::from_store(store)?;
        // Never zero: a window of 0 would delete the record this very commit just wrote.
        s.retain = Some(retain.max(1));
        Ok(s)
    }

    /// **Tests only**: a fresh store over memory.
    #[cfg(test)]
    pub fn in_memory() -> Self {
        Self::from_store(Box::new(crate::chain_storage::kv::MemKvStore::new())).expect("an empty store")
    }

    #[cfg(any(test, feature = "fault-injection"))]
    pub fn from_lmdb_env(env: &crate::chain_storage::kv::ChainStateLmdb) -> Result<Self, AwardError> {
        Self::from_store(Box::new(env.awards.clone()))
    }

    pub fn tip_height(&self) -> Option<u64> {
        self.tip_height
    }

    /// How many heights of undo journal this store keeps behind the tip (`None`: all of them, i.e. opened with `from_store`).
    pub fn retention(&self) -> Option<u64> {
        self.retain
    }

    /// The LIVE award `(city, c)`, if registered. A pruned award (a tombstone) is not live: `None`; ask [`is_pruned_for`](Self::is_pruned_for).
    pub fn get_for(&self, city: u32, c: &[u8; 32]) -> Result<Option<StoredAward>, AwardError> {
        match self.load(city, c)? {
            Slot::Live(stored) => Ok(Some(stored)),
            Slot::Missing | Slot::Pruned => Ok(None),
        }
    }

    /// The first LIVE award (lowest city) registered under `c`, if any: a read for callers that hold only a `C` (the wire's stage items name an
    /// award by `C`; an honest `C` has ONE row, Story 17.12). A pruned award is not live: `None`.
    pub fn get(&self, c: &[u8; 32]) -> Result<Option<StoredAward>, AwardError> {
        for city in self.cities_of(c)? {
            if let Slot::Live(stored) = self.load(city, c)? {
                return Ok(Some(stored));
            }
        }
        Ok(None)
    }

    /// **Story 9.3: a digest of the award table for the ten-node agreement check** (a read; consensus covers none of it). Walks every award
    /// row in key order and hashes what is PUBLIC and carries no release-to-output link: for a live award `C`, `code`, city, total,
    /// the schedule, expiry, progress, released, encumbered, whether it is bound and linked, settled; for a tombstone, `C`. The bound payee and the last
    /// link are NOT hashed (nor returned): they are not needed for agreement. ⚠️ This protects nothing about privacy: the payee is public in
    /// the block's sync item and the release note's `pk` is served by `GetAgcPublicNotes` (D-204 P-12, D-205). It is a scan: the caller caches it per tip (I-10).
    pub fn public_table(&self) -> Result<AwardTable, AwardError> {
        let prefix = [AWARD_PREFIX];
        let mut h = Sha256::new();
        h.update(AWARD_TABLE_DIGEST_TAG);
        let (mut live, mut settled, mut tombstones) = (0u64, 0u64, 0u64);
        let mut from = prefix.to_vec();
        while let Some((key, value)) = self.store.seek_prefix(&prefix, &from)? {
            if key.len() != AWARD_KEY_BYTES {
                return Err(AwardError::Corrupt("an award row key of the wrong width"));
            }
            if value.len() == TOMBSTONE_BYTES {
                tombstones += 1;
                h.update([0u8]);
                h.update(&key[1..]);
            } else {
                let s = StoredAward::decode(&value)?;
                if s.award.settled {
                    settled += 1;
                } else {
                    live += 1;
                }
                h.update([1u8]);
                h.update(&key[1..]);
                h.update(s.terms.code);
                h.update(s.terms.city.to_be_bytes());
                h.update(s.award.total.to_be_bytes());
                h.update((s.terms.schedule.len() as u32).to_be_bytes());
                for bps in &s.terms.schedule {
                    h.update(bps.to_be_bytes());
                }
                h.update(s.terms.expiry_epoch.to_be_bytes());
                h.update(s.award.progress_bps.to_be_bytes());
                h.update(s.award.released.to_be_bytes());
                h.update(s.award.encumbered.to_be_bytes());
                h.update([match (s.chain.payee.is_some(), s.chain.linked) {
                    (false, _) => 0u8,
                    (true, false) => 1,
                    (true, true) => 2,
                }]);
                // Story 9.12: the sync height is consensus state (it gates the first release), so the public table commits to it.
                h.update(s.chain.sync_height.to_be_bytes());
                h.update([u8::from(s.award.settled)]);
            }
            from = key;
            from.push(0);
        }
        let releases_made = self.releases_made()?;
        h.update(releases_made.to_be_bytes());
        Ok(AwardTable { live, settled, tombstones, releases_made, digest: h.finalize().into() })
    }

    /// How many releases this chain has made (Story 2.19): the number of release notes in the tree.
    pub fn releases_made(&self) -> Result<u64, AwardError> {
        match self.store.get(&RELEASE_COUNT_KEY)? {
            None => Ok(0),
            Some(b) => Ok(u64::from_be_bytes(b.try_into().map_err(|_| AwardError::Corrupt("the release counter was not 8 bytes"))?)),
        }
    }

    /// Whether `(city, c)` was pruned: its row is a 32-byte tombstone. While the tombstone lives the pair cannot be registered again; once it is dropped
    /// (Story 9.6, `drop_tombstones`) this is `false`, and `C` (which binds its expiry, Story 9.7, and its city, Story 17.12) is refused by the window or,
    /// under another expiry, is a different `C` that can never sync or pay.
    pub fn is_pruned_for(&self, city: u32, c: &[u8; 32]) -> Result<bool, AwardError> {
        Ok(matches!(self.load(city, c)?, Slot::Pruned))
    }

    /// Whether any city's row under `c` is a tombstone. **Tests only**: a scan of the tombstone index (a tombstone has no `C` index entry).
    #[cfg(test)]
    pub fn is_pruned(&self, c: &[u8; 32]) -> Result<bool, AwardError> {
        let prefix = [TOMBSTONE_INDEX_PREFIX];
        let mut from = prefix.to_vec();
        while let Some((k, _)) = self.store.seek_prefix(&prefix, &from)? {
            if k.len() == TOMBSTONE_INDEX_KEY_BYTES && k[9..41] == c[..] {
                return Ok(true);
            }
            from = k;
            from.push(0);
        }
        Ok(false)
    }

    /// Every city that holds a row (live or tombstone) under `c`, ascending: the `C` index.
    fn cities_of(&self, c: &[u8; 32]) -> Result<Vec<u32>, AwardError> {
        let mut stream = Vec::with_capacity(33);
        stream.push(C_INDEX_PREFIX);
        stream.extend_from_slice(c);
        let (mut out, mut from) = (Vec::new(), stream.clone());
        while let Some((k, _)) = self.store.seek_prefix(&stream, &from)? {
            if k.len() != AWARD_KEY_BYTES {
                return Err(AwardError::Corrupt("a C index key of the wrong width"));
            }
            out.push(u32::from_be_bytes(k[33..37].try_into().expect("4")));
            from = k;
            from.push(0);
        }
        Ok(out)
    }

    /// **The row a stage item for `c` means.** One row: that one. Several (another city's key registered the same `C`): the one `prefer` accepts, else the
    /// first live one, else the tombstone or nothing. A squat's terms do not hash to `C` and it never syncs, so `prefer` (the commitment check for a
    /// sync, a bound payee for a release) picks the genuine award.
    fn resolve(&self, c: &[u8; 32], mut prefer: impl FnMut(&StoredAward) -> bool) -> Result<Slot, AwardError> {
        let cities = self.cities_of(c)?;
        let (mut first_live, mut pruned) = (None, false);
        for &city in &cities {
            match self.load(city, c)? {
                Slot::Live(stored) => {
                    if cities.len() == 1 || prefer(&stored) {
                        return Ok(Slot::Live(stored));
                    }
                    first_live.get_or_insert(stored);
                },
                Slot::Pruned => pruned = true,
                Slot::Missing => return Err(AwardError::Corrupt("a C index entry has no award row")),
            }
        }
        Ok(match first_live {
            Some(stored) => Slot::Live(stored),
            None if pruned => Slot::Pruned,
            None => Slot::Missing,
        })
    }

    /// **Story 17.12: the city a stage SYNC for `c` will move**: the live row whose terms hash to `c` under `k1_public` (a lone row: itself). `None`: no live row.
    /// The block's judge and apply call this before the item runs, so the item's city is the one `sync_core` resolves.
    pub fn sync_city(&self, c: &[u8; 32], k1_public: &[u8; 32], hasher: &mut Poseidon2) -> Result<Option<u32>, AwardError> {
        let slot = self.resolve(c, |s| {
            phase1_math::award_commitment(|i| hasher.sponge(i), &s.terms.code, k1_public, s.terms.expiry_epoch, s.terms.city)
                .is_ok_and(|h| h == *c)
        })?;
        Ok(match slot {
            Slot::Live(stored) => Some(stored.terms.city),
            Slot::Missing | Slot::Pruned => None,
        })
    }

    /// **Story 17.12: the city a stage RELEASE for `c` will move**: the live row with a bound payee (a lone row: itself). `None`: no live row.
    pub fn release_city(&self, c: &[u8; 32]) -> Result<Option<u32>, AwardError> {
        Ok(match self.resolve(c, |s| s.chain.payee.is_some())? {
            Slot::Live(stored) => Some(stored.terms.city),
            Slot::Missing | Slot::Pruned => None,
        })
    }

    /// Every city with a LIVE row under `c`, ascending (the touched set of a block names all of them: a stage item may mean any).
    pub fn live_cities_of(&self, c: &[u8; 32]) -> Result<Vec<u32>, AwardError> {
        let mut out = Vec::new();
        for city in self.cities_of(c)? {
            if matches!(self.load(city, c)?, Slot::Live(_)) {
                out.push(city);
            }
        }
        Ok(out)
    }

    /// **Story 23.3 (DW-1571, D-844 item 7): is registering `(city, c)` at `epoch` CERTAINLY a duplicate?** A lookup, no signature: judged BEFORE any signature check
    /// so a copy of an applied award, carrying its published Ed25519 half and a junk SLH-DSA half, costs one read and not an SLH-DSA verify.
    /// ⛔ Only what no prune can change in the block that judges it: a LIVE row whose expiry is at or after `epoch` stays a row or becomes a tombstone that
    /// is not dropped before `epoch > expiry`, so the `C` is still spent (the model's duplicate rule is unchanged: this refuses early only what `register_paying`
    /// would refuse). With `include_tombstones` (the item lane's own policy, which admits nothing consensus has not judged) a tombstone counts too when the item
    /// itself declares an expiry at or after `epoch`.
    pub fn is_certain_duplicate(
        &self,
        city: u32,
        c: &[u8; 32],
        item_expiry: u32,
        epoch: u32,
        include_tombstones: bool,
    ) -> Result<bool, AwardError> {
        Ok(match self.load(city, c)? {
            Slot::Missing => false,
            Slot::Live(stored) => stored.terms.expiry_epoch >= epoch,
            Slot::Pruned => include_tombstones && item_expiry >= epoch,
        })
    }

    /// **Story 23.3 (DW-1571): is the award a cancellation names ALREADY SETTLED?** A LIVE settled row is refused by `cancel_paying` whatever a prune does to it
    /// (expired, settled or pruned, the cancellation is refused), so a copy of an applied cancellation is refused here before its signature is checked.
    pub fn is_settled(&self, city: u32, c: &[u8; 32]) -> Result<bool, AwardError> {
        Ok(matches!(self.load(city, c)?, Slot::Live(stored) if stored.award.settled))
    }

    fn load(&self, city: u32, c: &[u8; 32]) -> Result<Slot, AwardError> {
        match self.store.get(&award_key(city, c))? {
            None => Ok(Slot::Missing),
            Some(b) if b.len() == TOMBSTONE_BYTES => {
                if b.as_slice() != c.as_slice() {
                    return Err(AwardError::Corrupt("a tombstone does not hold its own C"));
                }
                Ok(Slot::Pruned)
            },
            Some(b) => {
                Ok(Slot::Live(StoredAward::decode(&b)?))
            },
        }
    }

    /// The one write (and delete) of the table inside a block: journals the key's before-image, then writes.
    fn write(&mut self, key: Vec<u8>, value: Option<Vec<u8>>) -> Result<(), AwardError> {
        let before = self.store.get(&key)?;
        self.pending.push((key.clone(), before));
        match value {
            Some(v) => self.store.put(&key, &v)?,
            None => self.store.delete(&key)?,
        }
        Ok(())
    }

    /// The first (oldest-expiry) entry of one city's index stream, as `(expiry, C)`; with `after`, the first entry strictly after
    /// that index key. `prune_touched` resumes a stream after the row it just pruned, so a seek never steps back over the rows
    /// this block deleted (each would cost a layered store one more seek: quadratic in the prunes, DW-347).
    fn front(&self, prefix: u8, city: u32, after: Option<&[u8]>) -> Result<Option<(u32, [u8; 32])>, AwardError> {
        let mut stream = [0u8; 5];
        stream[0] = prefix;
        stream[1..].copy_from_slice(&city.to_be_bytes());
        let from = match after {
            Some(key) => {
                let mut from = key.to_vec();
                from.push(0);
                from
            },
            None => stream.to_vec(),
        };
        match self.store.seek_prefix(&stream, &from)? {
            None => Ok(None),
            Some((k, _)) if k.len() == 41 => {
                let expiry = u32::from_be_bytes(k[5..9].try_into().expect("4"));
                let c: [u8; 32] = k[9..41].try_into().expect("32");
                Ok(Some((expiry, c)))
            },
            Some(_) => Err(AwardError::Corrupt("an index key of the wrong width")),
        }
    }

    /// **Story 17.13: the first entry of one city's REVISION stream** (`0x07`), as `(key_revision, expiry, C)`; with `after`, the first entry strictly after
    /// that revision-index key. One seek.
    fn rev_front(&self, city: u32, after: Option<&[u8]>) -> Result<Option<(u32, u32, [u8; 32])>, AwardError> {
        let mut stream = [0u8; 5];
        stream[0] = REV_INDEX_PREFIX;
        stream[1..].copy_from_slice(&city.to_be_bytes());
        let from = match after {
            Some(key) => {
                let mut from = key.to_vec();
                from.push(0);
                from
            },
            None => stream.to_vec(),
        };
        match self.store.seek_prefix(&stream, &from)? {
            None => Ok(None),
            Some((k, _)) if k.len() == REV_INDEX_KEY_BYTES => {
                let revision = u32::from_be_bytes(k[5..9].try_into().expect("4"));
                let expiry = u32::from_be_bytes(k[9..13].try_into().expect("4"));
                let c: [u8; 32] = k[13..45].try_into().expect("32");
                Ok(Some((revision, expiry, c)))
            },
            Some(_) => Err(AwardError::Corrupt("a revision index key of the wrong width")),
        }
    }

    /// **Story 10.5 (`mechanisms.md` §3 item 8 (b), D-215 item 3 (ii)): does `city` have encumbrance at `epoch`?** A READ-ONLY test of the live index:
    /// an award that is registered, unsettled and NOT expired at `epoch` (`expiry_epoch >= epoch`; the award expires when `epoch > expiry_epoch`) with
    /// a remainder left (`encumbered - released`). ⛔ An award that has expired but has not been pruned yet counts as ZERO: its remainder frees at the
    /// next touch, and a removal must not wait for a prune the lazy rule may defer for ever. The sum is judged by `phase1_math::removal_applicable`
    /// (NFR4, one copy). Cost: one seek and the unexpired rows of ONE city, and a city that is frozen has none by the boundary.
    pub fn encumbered_at(&self, city: u32, epoch: u32) -> Result<bool, AwardError> {
        self.encumbered_at_with(city, epoch, 0)
    }

    /// **[`encumbered_at`](Self::encumbered_at) with Story 16.24's void** (`mechanisms.md` §5 item 11): an award registered under a key revision below
    /// `in_force_revision` (the city's revision in force at `epoch`) is VOIDED and counts as ZERO, as an expired one does, so a removal is not stalled by
    /// a voided award that the lazy rule may leave unpruned. `0` means no re-key in force: nothing is void.
    pub fn encumbered_at_with(&self, city: u32, epoch: u32, in_force_revision: u32) -> Result<bool, AwardError> {
        let mut stream = [0u8; 5];
        stream[0] = LIVE_INDEX_PREFIX;
        stream[1..].copy_from_slice(&city.to_be_bytes());
        let mut from = stream.to_vec();
        from.extend_from_slice(&epoch.to_be_bytes());
        let (mut encumbered, mut released) = (0u128, 0u128);
        while let Some((key, _)) = self.store.seek_prefix(&stream, &from)? {
            if key.len() != 41 {
                return Err(AwardError::Corrupt("an index key of the wrong width"));
            }
            let c: [u8; 32] = key[9..41].try_into().expect("32");
            match self.load(city, &c)? {
                Slot::Live(stored) if phase1_math::rekey::voided(stored.key_revision, in_force_revision) => {},
                Slot::Live(stored) => {
                    encumbered = encumbered.saturating_add(stored.award.encumbered);
                    released = released.saturating_add(stored.award.released);
                },
                Slot::Missing | Slot::Pruned => return Err(AwardError::Corrupt("an indexed award has no live row")),
            }
            from = key;
            from.push(0);
        }
        Ok(!phase1_math::removal_applicable(encumbered, released))
    }

    /// **Tests only (Story 10.5 review): plants a live, claimed award row for `city` expiring at `expiry`**, as if it had been registered before the
    /// Foundation's seal froze the city (which no consistent chain can arrange for an award that outlives the boundary). Writes the row and its live
    /// index entry and nothing else; the caller commits the staging.
    #[cfg(test)]
    pub(crate) fn plant_live_award_for_test(&mut self, city: u32, expiry: u32, c: u8) -> Result<(), AwardError> {
        self.plant_live_award_at_revision_for_test(city, expiry, c, 0)
    }

    /// **Tests only (Story 17.13): [`plant_live_award_for_test`](Self::plant_live_award_for_test) under key revision `revision`**, with its revision-index entry. Moves no counter.
    #[cfg(test)]
    pub(crate) fn plant_live_award_at_revision_for_test(&mut self, city: u32, expiry: u32, c: u8, revision: u32) -> Result<(), AwardError> {
        let commitment = [c; 32];
        let terms = AwardTerms { code: [0x0C; 32], city, total: phase1_math::COIN, schedule: vec![10_000], commitment, expiry_epoch: expiry };
        let mut award = Award::new(terms.total, expiry);
        award.encumbered = terms.total;
        let record = StoredAward { terms: terms.clone(), award, chain: ChainState::default(), key_revision: revision };
        self.write(award_key(city, &commitment).to_vec(), Some(record.encode()))?;
        self.write(c_index_key(&commitment, city), Some(vec![1]))?;
        self.write(rev_index_key(city, revision, expiry, &commitment), Some(vec![1]))?;
        self.write(index_key(LIVE_INDEX_PREFIX, city, expiry, &commitment), Some(vec![1]))
    }

    pub fn begin_block(&mut self, height: u64) -> Result<(), AwardError> {
        if self.open_height.is_some() {
            return Err(AwardError::BlockAlreadyOpen);
        }
        let expected = self.tip_height.map_or(0, |t| t.saturating_add(1));
        if height != expected {
            return Err(AwardError::NonSequentialHeight { expected, got: height });
        }
        self.open_height = Some(height);
        self.pending.clear();
        Ok(())
    }

    /// **Registers an award** at `epoch`, in the open block: the one signature, the shape, the duplicate `C`, then the claim
    /// (R-14 and §5.2a's cap) in `cities`. **Rejects, never clamps; on `Err` nothing is staged by this call** (every check
    /// that can refuse comes before the first write, and the claim is the last check and the first write).
    ///
    /// ⛔ The signature is checked by `CityKeys::verify_city_sig`, the one implementation, over the digest of every field,
    /// against the key stored for `terms.city` and no other.
    pub fn register(
        &mut self,
        signed: &SignedAward,
        keys: &CityKeys,
        cities: &mut CityCounters,
        epoch: u32,
    ) -> Result<(), AwardError> {
        // Story 2.18: ONE copy of the rules. `register` is `register_paying` with no fee (`charge_fee(0)` changes nothing), so
        // every test of `register` exercises the code every block runs.
        self.register_paying(signed, keys, cities, epoch, 0).map(|_| ())
    }

    /// **Story 2.18 (D-128): `register`, and the fee of the item that carried it.** Exactly `register`'s order (shape,
    /// signature, duplicate `C`), then the claim and the fee together in the counters (`CityCounters::claim_paying`), so the
    /// fee is under R-14 and the epoch's cap beside the award's total. Atomic: on `Err` nothing is staged by this call.
    /// Returns the part of the fee consensus MINTS.
    pub fn register_paying(
        &mut self,
        signed: &SignedAward,
        keys: &CityKeys,
        cities: &mut CityCounters,
        epoch: u32,
        fee: u128,
    ) -> Result<u128, AwardError> {
        self.open_height.ok_or(AwardError::NoOpenBlock)?;
        let terms = &signed.terms;
        // The model states every rule once (`phase1_math::AwardRegistry::register`); the node supplies the signature verdict
        // and the storage. The order is the model's, so the same input is refused for the same reason in both: shape,
        // signature, duplicate `C`, then the claim (and the fee) in the counters, the only write and the last check.
        terms.validate_shape().map_err(AwardError::Rule)?;
        if !keys
            .try_verify_city_sig_at(terms.city, epoch, &terms.digest(&self.chain_genesis), &signed.signature)
            .map_err(|e| AwardError::Cities(CityError::Terms(e.to_string())))?
        {
            return Err(AwardError::Rule("award: the signature does not verify under the city's own key"));
        }
        // Story 9.7 (D-135, `mechanisms.md` §5 item 1b): a `C` no hash can output is refused here, before the duplicate-`C` check
        // (the model's order). The rule is the model's (NFR4); a node test pins its modulus to `BN254_FR_MODULUS_BE`.
        terms.check_commitment_canonical().map_err(AwardError::Rule)?;
        // Story 17.12 (DR-21): `code` must be canonical, as `C` must be (the model's rule, beside the `C` check).
        terms.check_code_canonical().map_err(AwardError::Rule)?;
        // A tombstone counts: a pruned award's `(city, C)` can never be re-used (`mechanisms.md` §5 items 6 and 10). Story 17.12: the pair, not `C`.
        if self.store.get(&award_key(terms.city, &terms.commitment))?.is_some() {
            return Err(AwardError::Rule("award: duplicate C"));
        }
        // Story 9.1 (D-130, DW-342): not already expired, and not more than MAX_AWARD_EXPIRY_EPOCHS ahead.
        terms.check_expiry_window(epoch).map_err(AwardError::Rule)?;
        // Story 10.5 (I18, `mechanisms.md` §3 item 8): ⛔ THE NEW-AWARD FREEZE. From the block that carries the Foundation's seal, a city that seal
        // names for removal registers no new award (a replacement seal that no longer names it lifts this at once, I23). Awards already in flight
        // expire within MAX_AWARD_EXPIRY_EPOCHS (6) and the boundary is DECISION_NOTICE_EPOCHS (12) away, so the city reaches zero encumbrance in
        // time; without this a city could stall its own removal by registering a fresh award every epoch.
        if cities.named_for_removal(terms.city, epoch)? {
            return Err(AwardError::Rule(
                "award: the city is named for removal in the Foundation's sealed term decision: it registers no new award until a replacement seal lifts it",
            ));
        }
        // Story 16.24 (D-812 item 5): ⛔ THE RE-KEY FREEZE. From the block AFTER a re-key's seal until it takes effect the city registers no new award, so a thief
        // holding a stolen key cannot build a fresh hash chain over a treasury the Foundation is already taking back. Read beside the removal freeze, from
        // the same resolver; it is the revision in force that the award is stored under (the void judges by it).
        let key = cities.key_status(terms.city, epoch)?;
        if key.pending {
            return Err(AwardError::Rule(Op::Award.being_replaced()));
        }
        let mut award = Award::new(terms.total, terms.expiry_epoch);
        let mint = cities.claim_paying(terms.city, &mut award, fee, epoch)?;
        let record = StoredAward { terms: terms.clone(), award, chain: ChainState::default(), key_revision: key.revision };
        self.write(award_key(terms.city, &terms.commitment).to_vec(), Some(record.encode()))?;
        self.write(c_index_key(&terms.commitment, terms.city), Some(vec![1]))?;
        self.write(index_key(LIVE_INDEX_PREFIX, terms.city, terms.expiry_epoch, &terms.commitment), Some(vec![1]))?;
        // Story 17.13: the revision index mirrors the live index, in the same batch.
        self.write(rev_index_key(terms.city, key.revision, terms.expiry_epoch, &terms.commitment), Some(vec![1]))?;
        Ok(mint)
    }

    /// **Story 2.18 (D-128): `cancel`, and the fee of the item that carried it** (`CityCounters::cancel_paying`). Same order as
    /// `cancel`: signature, lookup, identity, expiry, settlement, then the fee. ⚠️ The fee is charged OUTSIDE the monthly cap (D-829,
    /// Story 17.14, amending D-128/D-205: the old rule, "a city that has used ALL of this epoch's cap cannot cancel", is gone);
    /// R-14 still bounds it. Returns `(remainder, mint)`.
    pub fn cancel_paying(
        &mut self,
        signed: &SignedCancel,
        keys: &CityKeys,
        cities: &mut CityCounters,
        epoch: u32,
        fee: u128,
    ) -> Result<(u128, u128), AwardError> {
        self.open_height.ok_or(AwardError::NoOpenBlock)?;
        let t = &signed.terms;
        if !keys
            .try_verify_city_sig_at(t.city, epoch, &t.digest(&self.chain_genesis), &signed.signature)
            .map_err(|e| AwardError::Cities(CityError::Terms(e.to_string())))?
        {
            return Err(AwardError::Rule("cancel: the signature does not verify under the city's own key"));
        }
        let mut stored = match self.load(t.city, &t.commitment)? {
            Slot::Live(stored) => stored,
            Slot::Missing => return Err(AwardError::Rule("cancel: no award is registered under this C")),
            Slot::Pruned => return Err(AwardError::Rule("cancel: no live award under this C (it was pruned)")),
        };
        if stored.terms.code != t.code || stored.terms.city != t.city {
            return Err(AwardError::Rule("cancel: the code or city is not this award's own"));
        }
        check_key_state(cities, &stored, epoch, Op::Cancel)?;
        if epoch > stored.award.expiry_epoch {
            return Err(AwardError::Rule("cancel: award has expired"));
        }
        let mut award = stored.award.clone();
        let out = cities.cancel_paying(t.city, &mut award, fee, epoch)?;
        stored.award = award;
        self.write(award_key(t.city, &t.commitment).to_vec(), Some(stored.encode()))?;
        self.settle_index(&stored)?;
        Ok(out)
    }

    /// **A scratch copy of this store** for the judging pass (Story 2.18, D-127 §3.2): the same tip, reading `store` (a handle
    /// to the award table as it stands) and writing only to memory. Drop it and nothing happened.
    pub(crate) fn scratch_over(&self, store: Box<dyn KvStore>) -> AwardStore {
        AwardStore {
            store: Box::new(crate::chain_storage::kv::OverlayKvStore::over(store)),
            tip_height: self.tip_height,
            open_height: None,
            retain: None,
            pending: Vec::new(),
            first_release_depth: self.first_release_depth,
            chain_genesis: self.chain_genesis,
        }
    }

    /// **Story 5.3, the first sync** (D-45 item 3; Story 9.7, D-132): `H(TAG_AWARD_COMMIT, code, K1_hi, K1_lo, expiry) == C`, with
    /// the REGISTERED award's expiry, through the node's one Poseidon2 handle, and `k1`'s signature over `(C, payee)` verifies
    /// under `K1`. ⛔ `k1` itself is never an input: a relay that copies a waiting sync cannot change the payee, because it cannot
    /// sign. Binds `payee` and stores `K1` as the last verified link. **Releases 0%**: the award was already encumbered at
    /// registration. Rejects, never clamps; on `Err` nothing is staged. A hasher error is a rejection, and the guard in
    /// `Poseidon2::sponge` keeps the handle alive. ⛔ **Test-only (Jean's N6):** no fee, so no re-key freeze check; consensus callers use `sync_paying`.
    #[cfg(test)]
    pub fn sync(
        &mut self,
        c: &[u8; 32],
        k1_public: &[u8; 32],
        payee: Field,
        signature: &[u8; K1_SIGNATURE_BYTES],
        epoch: u32,
        hasher: &mut Poseidon2,
    ) -> Result<(), AwardError> {
        self.sync_with(|i| hasher.sponge(i), c, k1_public, payee, signature, epoch)
    }

    /// `sync` over any sponge (the test seam: a poisoned hasher). The rule is `phase1_math::check_sync`. ⛔ **Test-only (Jean's N6):** it passes no fee,
    /// so it skips the re-key freeze (`check_key_state` runs only on the paying path); consensus callers use `sync_paying`.
    #[cfg(test)]
    pub fn sync_with<E>(
        &mut self,
        sponge: impl FnMut(&[Field]) -> Result<Field, E>,
        c: &[u8; 32],
        k1_public: &[u8; 32],
        payee: Field,
        signature: &[u8; K1_SIGNATURE_BYTES],
        epoch: u32,
    ) -> Result<(), AwardError> {
        self.sync_core(sponge, c, k1_public, payee, signature, epoch, None).map(|_| ())
    }

    /// **Story 9.1 (D-128): a stage sync and the fee of the item that carried it.** `sync`'s order, then the fee through the
    /// award's own city's counters (`CityCounters::charge_fee_uncapped`: R-14 only, D-205), the last check and the first write.
    /// Returns the part of the fee consensus MINTS.
    pub fn sync_paying(
        &mut self,
        c: &[u8; 32],
        k1_public: &[u8; 32],
        payee: Field,
        signature: &[u8; K1_SIGNATURE_BYTES],
        epoch: u32,
        hasher: &mut Poseidon2,
        cities: &mut CityCounters,
        fee: u128,
    ) -> Result<u128, AwardError> {
        self.sync_core(|i| hasher.sponge(i), c, k1_public, payee, signature, epoch, Some((cities, fee)))
    }

    fn sync_core<E>(
        &mut self,
        sponge: impl FnMut(&[Field]) -> Result<Field, E>,
        c: &[u8; 32],
        k1_public: &[u8; 32],
        payee: Field,
        signature: &[u8; K1_SIGNATURE_BYTES],
        epoch: u32,
        fee: Option<(&mut CityCounters, u128)>,
    ) -> Result<u128, AwardError> {
        let height = self.open_height.ok_or(AwardError::NoOpenBlock)?;
        let mut sponge = sponge;
        // Story 17.12: the row is the one whose terms hash to `C` (a squat's do not); a lone row is taken as it stands and judged by `check_sync`.
        let mut stored = match self.resolve(c, |s| {
            phase1_math::award_commitment(&mut sponge, &s.terms.code, k1_public, s.terms.expiry_epoch, s.terms.city)
                .is_ok_and(|h| h == *c)
        })? {
            Slot::Live(stored) => stored,
            Slot::Missing => return Err(AwardError::Rule("sync: no award is registered under this C")),
            Slot::Pruned => return Err(AwardError::Rule("sync: no live award under this C (it was pruned)")),
        };
        // Story 16.24: the consensus path (a fee, so a city's counters) is frozen while the city's re-key is pending and refuses a voided award.
        if let Some((cities, _)) = &fee {
            check_key_state(cities, &stored, epoch, Op::Sync)?;
        }
        phase1_math::check_sync::<E, Ed25519Strict>(
            &mut sponge,
            &stored.terms,
            &stored.award,
            &stored.chain,
            k1_public,
            &payee,
            signature,
            epoch,
            &self.chain_genesis,
        )
        .map_err(AwardError::Rule)?;
        // Story 2.19 (DW-149): the payee becomes a note's `pk`, which the hash refuses unless it is a canonical field element (D-61), so
        // a non-canonical payee would strand the award at its first release. Refused here, where it can still be refused.
        if !crate::validation::payment::is_canonical_field(&payee) {
            return Err(AwardError::Rule("sync: the payee is not a canonical field element"));
        }
        let mint = match fee {
            Some((cities, fee)) => cities.charge_fee_uncapped(stored.terms.city, fee, epoch)?,
            None => 0,
        };
        stored.chain = ChainState { payee: Some(payee), last_link: *k1_public, linked: false, sync_height: height };
        self.write(award_key(stored.terms.city, c).to_vec(), Some(stored.encode()))?;
        Ok(mint)
    }

    /// **Story 5.3, one release** (D-45 item 2, D-47): `bps` is the award's next checkpoint and
    /// `H(TAG_PROGRESS_LINK, code, k_i) == the last verified link`, then the tranche (`due = total * bps / 10000 - released`,
    /// computed by the model's `Award::advance` through `CityCounters::release_tranche`) pays out of the WIPF to the payee
    /// bound at the first sync. ⛔ One hash: no signature, no lookup, no network (N-2). ⛔ Not capped (D-45 item 6). Anyone may
    /// submit the link; the payee is the bound one regardless. **On `Err` nothing is staged**: every check that can refuse
    /// comes before the first write, and the counters' release is the last check and the first write.
    pub fn release(
        &mut self,
        c: &[u8; 32],
        k_i: &Field,
        bps: u16,
        cities: &mut CityCounters,
        epoch: u32,
        hasher: &mut Poseidon2,
    ) -> Result<Released, AwardError> {
        self.release_with(|i| hasher.sponge(i), c, k_i, bps, cities, epoch)
    }

    /// `release` over any sponge (the test seam). The rule is `phase1_math::check_release`.
    pub fn release_with<E>(
        &mut self,
        sponge: impl FnMut(&[Field]) -> Result<Field, E>,
        c: &[u8; 32],
        k_i: &Field,
        bps: u16,
        cities: &mut CityCounters,
        epoch: u32,
    ) -> Result<Released, AwardError> {
        self.release_core(sponge, c, k_i, bps, cities, epoch, 0).map(|(released, _)| released)
    }

    /// **Story 9.1 (D-128): a stage release and the fee of the item that carried it**, as one atomic step in the city's counters
    /// (`CityCounters::release_paying`: the tranche first, then the fee under R-14 and the epoch's cap). Returns the release and
    /// the part of the FEE consensus mints.
    pub fn release_paying(
        &mut self,
        c: &[u8; 32],
        k_i: &Field,
        bps: u16,
        cities: &mut CityCounters,
        epoch: u32,
        hasher: &mut Poseidon2,
        fee: u128,
    ) -> Result<(Released, u128), AwardError> {
        self.release_core(|i| hasher.sponge(i), c, k_i, bps, cities, epoch, fee)
    }

    fn release_core<E>(
        &mut self,
        sponge: impl FnMut(&[Field]) -> Result<Field, E>,
        c: &[u8; 32],
        k_i: &Field,
        bps: u16,
        cities: &mut CityCounters,
        epoch: u32,
        fee: u128,
    ) -> Result<(Released, u128), AwardError> {
        let height = self.open_height.ok_or(AwardError::NoOpenBlock)?;
        // Story 17.12: only a synced row can release, and only the genuine award of an honest `C` ever syncs.
        let mut stored = match self.resolve(c, |s| s.chain.payee.is_some())? {
            Slot::Live(stored) => stored,
            Slot::Missing => return Err(AwardError::Rule("release: no award is registered under this C")),
            Slot::Pruned => return Err(AwardError::Rule("release: no live award under this C (it was pruned)")),
        };
        // Story 16.24: frozen while the city's re-key is pending, refused once the award is void.
        check_key_state(cities, &stored, epoch, Op::Release)?;
        // Story 9.12: `height` is the open block's, so the tip it extends is `height - 1` (the model's rule).
        phase1_math::check_release(
            sponge,
            ed25519_public_of,
            &stored.terms,
            &stored.award,
            &stored.chain,
            k_i,
            bps,
            epoch,
            height,
            self.first_release_depth,
            &self.chain_genesis,
        )
        .map_err(AwardError::Rule)?;
        let payee = stored.chain.payee.ok_or(AwardError::Corrupt("a verified release has no bound payee"))?;
        let mut award = stored.award.clone();
        let ((due, mint), fee_mint) = cities.release_paying(stored.terms.city, &mut award, bps, fee, epoch)?;
        stored.award = award;
        stored.chain.last_link = *k_i;
        stored.chain.linked = true;
        self.write(award_key(stored.terms.city, c).to_vec(), Some(stored.encode()))?;
        self.settle_index(&stored)?;
        // Story 2.19: this release appends one note leaf (`derive_release_note`); the counter is what the alignment check reads.
        let made = self.releases_made()?.checked_add(1).ok_or(AwardError::Corrupt("the release counter overflowed a u64"))?;
        self.write(RELEASE_COUNT_KEY.to_vec(), Some(made.to_be_bytes().to_vec()))?;
        Ok((Released { payee, due, mint }, fee_mint))
    }

    /// An award that has just become settled moves from the live index to the settled one (same key tail), so a touch finds it
    /// at once. A no-op for an award that is still live.
    fn settle_index(&mut self, stored: &StoredAward) -> Result<(), AwardError> {
        if !stored.award.settled {
            return Ok(());
        }
        let t = &stored.terms;
        self.write(index_key(LIVE_INDEX_PREFIX, t.city, t.expiry_epoch, &t.commitment), None)?;
        self.write(rev_index_key(t.city, stored.key_revision, t.expiry_epoch, &t.commitment), None)?;
        self.write(index_key(SETTLED_INDEX_PREFIX, t.city, t.expiry_epoch, &t.commitment), Some(vec![1]))
    }

    /// **Lazy expiry (Story 9.1, D-129, `mechanisms.md` §5 item 10): prunes the award rows of the cities this block TOUCHED.**
    /// `touched` is every city the block credited, ascending. Candidates are each touched city's SETTLED rows and its LIVE rows
    /// whose expiry epoch has passed (`epoch > expiry`); at most `MAX_PRUNE_PER_BLOCK` are pruned, **oldest expiry first** across
    /// all touched cities (ties by city, then `C`), so a city with more waiting rows takes several blocks and every node picks
    /// the same ones. Cost: two seeks per touched city, and per prune one row read plus one seek that resumes the city's stream
    /// past the pruned entry (at most `MAX_PRUNE_PER_BLOCK`): bounded by the block's payments and a constant, never by the table.
    ///
    /// Each prune turns the row into a 32-byte tombstone of `C`. An unsettled expired award first disencumbers its remainder
    /// (`CityCounters::expire`, so it stops counting against the cap); a settled one frees nothing. `prepare(cities, city)` runs
    /// before a city's counters are written: the apply passes a no-op, the judging pass replays the epoch's opening and credits
    /// for that city on its scratch rows. Returns how many rows were pruned.
    pub fn prune_touched(
        &mut self,
        cities: &mut CityCounters,
        touched: &[u32],
        epoch: u32,
        mut prepare: impl FnMut(&mut CityCounters, u32) -> Result<(), CityError>,
    ) -> Result<usize, AwardError> {
        use std::{cmp::Reverse, collections::BinaryHeap};
        self.open_height.ok_or(AwardError::NoOpenBlock)?;
        // Nothing indexed anywhere (the usual case): two seeks, however many cities were touched.
        let any = |s: &Self, prefix: u8| -> Result<bool, AwardError> { Ok(s.store.seek_prefix(&[prefix], &[prefix])?.is_some()) };
        if !any(self, LIVE_INDEX_PREFIX)? && !any(self, SETTLED_INDEX_PREFIX)? {
            return Ok(0);
        }
        // Story 17.13 (DR-12): TWO kinds of candidate, merged in one heap, VOIDED before expired. (1) The front of a city's SETTLED stream (always
        // prunable) or LIVE stream if it has expired: the stream is ordered by `(expiry, C)`, so after a prune the next front is the first entry past
        // the pruned one. (2) The first entry of the city's REVISION stream (`0x07`, ordered by key revision) if its revision is VOIDED by the one in
        // force (Story 16.24, D-812 item 6): a voided award is reached whatever its place in the expiry order, so a newer, earlier-expiring award in
        // front of it hides nothing. The revision in force is read once per touched city, only when the table holds an award (the `any` guard above).
        let mut revisions: std::collections::HashMap<u32, u32> = std::collections::HashMap::with_capacity(touched.len());
        for &city in touched {
            revisions.insert(city, cities.key_status(city, epoch)?.revision);
        }
        // (class, expiry, city, C, stream, revision of a revision-stream entry else 0): class 0 is a voided award (through the revision stream), class 1 an expired or settled one.
        type Cand = (u8, u32, u32, [u8; 32], u8, u32);
        let candidate = |s: &Self, stream: u8, city: u32, after: Option<&[u8]>| -> Result<Option<Reverse<Cand>>, AwardError> {
            if stream == REV_INDEX_PREFIX {
                let in_force = revisions.get(&city).copied().unwrap_or(0);
                if in_force == 0 {
                    return Ok(None);
                }
                return Ok(match s.rev_front(city, after)? {
                    Some((revision, expiry, c)) if phase1_math::rekey::voided(revision, in_force) => Some(Reverse((0, expiry, city, c, stream, revision))),
                    _ => None,
                });
            }
            let Some((expiry, c)) = s.front(stream, city, after)? else { return Ok(None) };
            let due = stream == SETTLED_INDEX_PREFIX || epoch > expiry;
            Ok(due.then_some(Reverse((1, expiry, city, c, stream, 0))))
        };
        let mut heap = BinaryHeap::new();
        for &city in touched {
            for stream in [REV_INDEX_PREFIX, LIVE_INDEX_PREFIX, SETTLED_INDEX_PREFIX] {
                if let Some(c) = candidate(self, stream, city, None)? {
                    heap.push(c);
                }
            }
        }
        let mut pruned = 0usize;
        // An award both voided and expired is a candidate of two streams; the first pop prunes it and the second only advances its stream.
        let mut gone: std::collections::HashSet<(u32, [u8; 32])> = std::collections::HashSet::new();
        while pruned < phase1_math::MAX_PRUNE_PER_BLOCK {
            let Some(Reverse((_, expiry, city, c, stream, revision))) = heap.pop() else { break };
            if gone.insert((city, c)) {
                // A voided award is a LIVE row (its live-index entry goes with it); a stale pop below never reaches here.
                self.prune_one(cities, city, expiry, &c, if stream == REV_INDEX_PREFIX { LIVE_INDEX_PREFIX } else { stream }, epoch, &mut prepare)?;
                pruned += 1;
            }
            let resume = if stream == REV_INDEX_PREFIX {
                rev_index_key(city, revision, expiry, &c)
            } else {
                index_key(stream, city, expiry, &c)
            };
            if let Some(next) = candidate(self, stream, city, Some(&resume))? {
                heap.push(next);
            }
        }
        Ok(pruned)
    }

    #[allow(clippy::too_many_arguments)]
    fn prune_one(
        &mut self,
        cities: &mut CityCounters,
        city: u32,
        expiry: u32,
        c: &[u8; 32],
        prefix: u8,
        epoch: u32,
        prepare: &mut impl FnMut(&mut CityCounters, u32) -> Result<(), CityError>,
    ) -> Result<(), AwardError> {
        let stored = match self.load(city, c)? {
            Slot::Live(stored) => stored,
            Slot::Missing | Slot::Pruned => return Err(AwardError::Corrupt("an indexed award has no live row")),
        };
        if stored.terms.city != city || stored.terms.expiry_epoch != expiry || stored.award.settled != (prefix == SETTLED_INDEX_PREFIX)
        {
            return Err(AwardError::Corrupt("an index entry disagrees with its row"));
        }
        if !stored.award.settled {
            // The remainder disencumbers: the award stops counting against the cap (`Treasury::expire`, the model's rule), or, for an award that is
            // VOIDED before it has expired (Story 16.24), `Treasury::void`'s (the same arithmetic: `settle_remainder`).
            prepare(cities, city)?;
            let mut award = stored.award.clone();
            if epoch > expiry {
                cities.expire(city, &mut award, epoch)?;
            } else {
                let status = cities.key_status(city, epoch)?;
                if !phase1_math::rekey::voided(stored.key_revision, status.revision) {
                    return Err(AwardError::Corrupt("a live, unexpired award was pruned though its key is still in force"));
                }
                cities.void(city, &mut award, epoch)?;
            }
        }
        self.write(index_key(prefix, city, expiry, c), None)?;
        if prefix == LIVE_INDEX_PREFIX {
            self.write(rev_index_key(city, stored.key_revision, expiry, c), None)?;
        }
        self.write(award_key(city, c).to_vec(), Some(c.to_vec()))?;
        // A tombstone is no award a stage item can mean, so its `C` index entry goes with the row's life (a tombstone's state stays 111 B: row 37 + 32, index 41 + 1).
        self.write(c_index_key(c, city), None)?;
        // Story 9.6: the tombstone is indexed by the expiry its award carried, in the same journaled batch.
        self.write(tombstone_index_key(expiry, city, c), Some(vec![1]))
    }

    /// **Story 9.6 (D-134 (b), `mechanisms.md` §5 item 10): drops tombstones whose expiry has passed**, GLOBALLY (every city, touched or
    /// not), oldest expiry first (ties by `C`), at most `budget`: the block's `MAX_PRUNE_PER_BLOCK` less the rows `prune_touched` pruned
    /// (row prunes first: they free cap). The predicate is `epoch > expiry`, `check_expiry_window`'s refusal. One seek when nothing is due;
    /// otherwise one seek per drop, resumed past the dropped entry (DW-347). Rewinds restore what it deletes (every write is journaled).
    /// The rule is `phase1_math::AwardRegistry::drop_tombstones` (NFR4). Returns how many were dropped.
    pub fn drop_tombstones(&mut self, epoch: u32, budget: usize) -> Result<usize, AwardError> {
        self.open_height.ok_or(AwardError::NoOpenBlock)?;
        let prefix = [TOMBSTONE_INDEX_PREFIX];
        let mut dropped = 0usize;
        let mut after: Option<Vec<u8>> = None;
        while dropped < budget {
            let from = match &after {
                Some(k) => {
                    let mut f = k.clone();
                    f.push(0);
                    f
                },
                None => prefix.to_vec(),
            };
            let Some((key, _)) = self.store.seek_prefix(&prefix, &from)? else { break };
            if key.len() != TOMBSTONE_INDEX_KEY_BYTES {
                return Err(AwardError::Corrupt("a tombstone index key of the wrong width"));
            }
            let expiry = u32::from_be_bytes(key[1..5].try_into().expect("4"));
            if epoch <= expiry {
                break; // ordered by expiry: nothing later is due either
            }
            let city = u32::from_be_bytes(key[5..9].try_into().expect("4"));
            let c: [u8; 32] = key[9..41].try_into().expect("32");
            if !self.is_pruned_for(city, &c)? {
                return Err(AwardError::Corrupt("a tombstone index entry has no tombstone row"));
            }
            self.write(key.clone(), None)?;
            self.write(award_key(city, &c).to_vec(), None)?;
            dropped += 1;
            after = Some(key);
        }
        Ok(dropped)
    }

    /// **Story 9.6 (D-134 (b)): the block's whole prune step, the ONE call the judge and the apply both make.** First
    /// `prune_touched` (row prunes first: they free cap), then `drop_tombstones` in what the row prune left of the block's
    /// `MAX_PRUNE_PER_BLOCK`, so prunes and drops together never exceed it. Returns `(pruned, dropped)`.
    pub fn prune_and_drop(
        &mut self,
        cities: &mut CityCounters,
        touched: &[u32],
        epoch: u32,
        prepare: impl FnMut(&mut CityCounters, u32) -> Result<(), CityError>,
    ) -> Result<(usize, usize), AwardError> {
        let pruned = self.prune_touched(cities, touched, epoch, prepare)?;
        let dropped = self.drop_tombstones(epoch, phase1_math::MAX_PRUNE_PER_BLOCK.saturating_sub(pruned))?;
        Ok((pruned, dropped))
    }

    /// **Tests only (Story 17.13): how many entries the live index and the revision index hold** (a scan), which must be equal at every block boundary.
    #[cfg(test)]
    pub(crate) fn live_and_rev_index_counts(&self) -> Result<(usize, usize), AwardError> {
        let count = |prefix: u8| -> Result<usize, AwardError> {
            let p = [prefix];
            let (mut n, mut from) = (0usize, p.to_vec());
            while let Some((k, _)) = self.store.seek_prefix(&p, &from)? {
                n += 1;
                from = k;
                from.push(0);
            }
            Ok(n)
        };
        Ok((count(LIVE_INDEX_PREFIX)?, count(REV_INDEX_PREFIX)?))
    }

    /// How many tombstones are held (a scan: tests only, never a block path).
    #[cfg(test)]
    pub fn tombstone_count(&self) -> Result<usize, AwardError> {
        let prefix = [TOMBSTONE_INDEX_PREFIX];
        let (mut n, mut from) = (0usize, prefix.to_vec());
        while let Some((k, _)) = self.store.seek_prefix(&prefix, &from)? {
            n += 1;
            from = k;
            from.push(0);
        }
        Ok(n)
    }

    pub fn commit_block(&mut self) -> Result<(), AwardError> {
        let height = self.open_height.take().ok_or(AwardError::NoOpenBlock)?;
        // Always a record, even an empty one: `rollback_to` reads every height it undoes.
        self.store.put(&journal_key(height), &ser_journal(&std::mem::take(&mut self.pending)))?;
        self.store.put(&META_TIP_HEIGHT, &height.to_be_bytes())?;
        // Story 9.1 (D-130 §3 gap 1): the record that fell off the back of the retained window goes with this block, in its batch.
        if let Some(old) = self.retain.and_then(|r| height.checked_sub(r.max(1))) {
            self.store.delete(&journal_key(old))?;
        }
        self.tip_height = Some(height);
        Ok(())
    }

    /// Undoes every block above `target_height`, newest first, by writing back the before-image its journal recorded. Every
    /// record is read before anything is changed.
    pub fn rollback_to(&mut self, target_height: u64) -> Result<(), AwardError> {
        if self.open_height.is_some() {
            return Err(AwardError::BlockAlreadyOpen);
        }
        let tip = self.tip_height.ok_or(AwardError::NoHistory)?;
        if target_height >= tip {
            return Err(AwardError::CannotRollForward(target_height));
        }
        let mut records = Vec::new();
        for h in ((target_height + 1)..=tip).rev() {
            let bytes = self.store.get(&journal_key(h))?.ok_or(AwardError::MissingJournalRecord(h))?;
            records.push((h, de_journal(&bytes)?));
        }
        for (h, before) in records {
            for (key, value) in before.into_iter().rev() {
                match value {
                    None => self.store.delete(&key)?,
                    Some(v) => self.store.put(&key, &v)?,
                }
            }
            self.store.delete(&journal_key(h))?;
        }
        self.store.put(&META_TIP_HEIGHT, &target_height.to_be_bytes())?;
        self.tip_height = Some(target_height);
        Ok(())
    }

    /// **Story 5.7, a cancellation** (`design.md` §6.5a, D-46 item 4, D-52): ONE signature, against `city_key[city]` for the
    /// award's own city, over the digest of every field. Disencumbers `encumbered - released` (the counter only rises) and
    /// marks the award terminally settled, so no later link, release, sync or second cancellation is accepted. Returns the
    /// remainder. ⛔ Moves no money: `outflow` is untouched, and a paid tranche stays paid. Cap headroom already consumed this
    /// epoch is not refunded. The order is `phase1_math::AwardRegistry::cancel`'s: signature, lookup, identity, expiry,
    /// settlement. **On a rule refusal nothing is staged**: the counters' settlement is the last check and the first write (a
    /// storage error after it fails the whole block, whose batch is then discarded). Racing a
    /// release in one block is decided by position: whichever comes second sees the settled/paid state and is refused or
    /// moves only the remainder.
    pub fn cancel(
        &mut self,
        signed: &SignedCancel,
        keys: &CityKeys,
        cities: &mut CityCounters,
        epoch: u32,
    ) -> Result<u128, AwardError> {
        // Story 2.18: ONE copy of the rules. `cancel` is `cancel_paying` with no fee (`charge_fee(0)` changes nothing), so
        // every test of `cancel` exercises the code every block runs.
        self.cancel_paying(signed, keys, cities, epoch, 0).map(|(remainder, _)| remainder)
    }
}

/// Story 26.2 (D-919, D-925): the rules of this file that the genesis manifest carries, each read from the constant itself.
/// Story 26.10: the block's prune step on settled and expired awards, past the per-block budget, then the drop of expired
/// tombstones. The rows are planted as [`AwardStore::register`] writes them (a signature would need a city's key); everything that
/// prunes and drops is the live code.
pub(crate) fn kat_awards_prune(k: &mut crate::blocks::genesis_kats::Kat) {
    let memory = || Box::new(crate::chain_storage::kv::MemKvStore::new());
    let mut cities = CityCounters::from_stores(memory(), memory(), memory()).expect("fresh stores");
    let mut awards = AwardStore::from_store(memory()).expect("a fresh store");
    cities.begin_block(0).expect("an empty store");
    awards.begin_block(0).expect("an empty store");
    cities.write_genesis_roster().expect("the frozen roster");
    let mut planted: Vec<(u32, [u8; 32])> = Vec::new();
    let mut plant = |awards: &mut AwardStore, cities: &mut CityCounters, city: u32, expiry: u32, c: [u8; 32], settled: bool| {
        let terms = AwardTerms { code: [0x0c; 32], city, total: phase1_math::COIN, schedule: vec![10_000], commitment: c, expiry_epoch: expiry };
        let mut award = Award::new(terms.total, expiry);
        if settled {
            award.encumbered = terms.total;
            award.settled = true;
        } else {
            cities.claim(city, &mut award, 1).expect("within the cap");
        }
        let record = StoredAward { terms, award, chain: ChainState::default(), key_revision: 0 };
        let prefix = if settled { SETTLED_INDEX_PREFIX } else { LIVE_INDEX_PREFIX };
        let rows = [
            (award_key(city, &c).to_vec(), record.encode()),
            (c_index_key(&c, city), vec![1]),
            (rev_index_key(city, 0, expiry, &c), vec![1]),
            (index_key(prefix, city, expiry, &c), vec![1]),
        ];
        for (key, value) in rows {
            awards.write(key, Some(value)).expect("a memory store");
        }
        planted.push((city, c));
    };
    for city in [0u32, 1, 2] {
        cities.credit(city, 1_000_000_000_000).expect("on the roster");
        cities.open_epoch(city, 1).expect("the first epoch");
    }
    for i in 0..270u32 {
        let mut c = [0u8; 32];
        c[..4].copy_from_slice(&i.to_be_bytes());
        plant(&mut awards, &mut cities, i % 2, 2 + i % 3, c, true);
    }
    // Claimed and never settled: due only once its expiry is past. City 2 is not touched.
    for (city, expiry, tag) in [(0u32, 2u32, 0xa0u8), (1, 3, 0xa1), (0, 40, 0xa2), (2, 2, 0xa3)] {
        plant(&mut awards, &mut cities, city, expiry, [tag; 32], false);
    }
    cities.commit_block().expect("open");
    awards.commit_block().expect("open");
    for (height, epoch, touched) in [(1u64, 2u32, &[0u32, 1][..]), (2, 4, &[0, 1]), (3, 6, &[]), (4, 50, &[0])] {
        cities.begin_block(height).expect("in order");
        awards.begin_block(height).expect("in order");
        for city in [0u32, 1, 2] {
            cities.open_epoch(city, epoch).expect("a later epoch");
        }
        match awards.prune_and_drop(&mut cities, touched, epoch, |_, _| Ok(())) {
            Ok((pruned, dropped)) => {
                k.num(pruned as u128);
                k.num(dropped as u128);
            },
            Err(_) => k.flag(false),
        }
        cities.commit_block().expect("open");
        awards.commit_block().expect("open");
        for (city, c) in &planted {
            k.flag(awards.is_pruned_for(*city, c).unwrap_or(false));
            k.flag(matches!(awards.get_for(*city, c), Ok(Some(_))));
        }
        for city in [0u32, 1, 2] {
            let state = cities.state(city).expect("on the roster");
            k.num(state.encumbered_total);
            k.num(state.disencumbered_total);
        }
    }
}

pub(crate) fn genesis_values() -> Vec<(&'static str, String)> {
    vec![
        ("AWARD_DIGEST_TAG", hex::encode(AWARD_DIGEST_TAG)),
        ("CANCEL_DIGEST_TAG", hex::encode(CANCEL_DIGEST_TAG)),
    ]
}

#[cfg(test)]
mod tests;
