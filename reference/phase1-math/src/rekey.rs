//! Story 16.24 (D-812, D-814): a city's signing key MAY be replaced after genesis, by a re-key two keys sign. This module is the **model** of
//! what the chain does with a re-key once it is sealed (`docs/mechanisms.md` §5 item 11 is the rule; §2 defines the constants; this file defines
//! none). It is dependency-free and knows no network, no signature and no store (NFR4): the node calls it and never restates it.
//!
//! * **A pure function of what was sealed.** The key in force for a city at an epoch is its BASE key (the genesis table's, or the key of the term
//!   decision that added it) overlaid by the re-keys sealed so far. Nothing is applied at the switch: [`CityKeyRecord::key_at`] reads the record and
//!   the epoch, so a rewind that un-seals a re-key un-switches it with no write (I11, D-129).
//! * **One pending re-key per city.** A second seal before the switch REPLACES the first and restarts the clock ([`CityKeyRecord::apply`]). The
//!   replaced key is never in force.
//! * **A revision per city, each exactly the previous + 1, from 1** (the base key is revision 0): the replay defence, and (D-825 §2) no batch can
//!   jump ahead, so the other key pair can always seal the next one.
//! * **The void** ([`voided`]): an award registered under revision `r` is void once a revision above `r` is in force.

use crate::{CityPublicKey, REKEY_DELAY_EPOCHS};

/// Why a re-key was refused by the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RekeyError {
    /// `revision` is not exactly the city's latest + 1 (the base key is revision 0, so the first re-key is 1). Also the end of the range: a city whose
    /// latest is `u32::MAX` has no next revision and can never be re-keyed again (reached only by 4 billion batches, since none can skip ahead).
    RevisionNotNext { latest: u32, got: u32 },
    /// The switch epoch (`seal_epoch + REKEY_DELAY_EPOCHS`) does not fit a `u32`.
    EpochOverflow,
}

/// The epoch from which a re-key sealed in `seal_epoch` is in force: `seal_epoch + REKEY_DELAY_EPOCHS` (D-812 item 4). `None` only past `u32::MAX`.
pub fn switch_epoch(seal_epoch: u32) -> Option<u32> {
    seal_epoch.checked_add(REKEY_DELAY_EPOCHS)
}

/// One key a city has been given by a re-key, and the epoch from which it is in force.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyVersion {
    pub revision: u32,
    pub key: CityPublicKey,
    pub switch_epoch: u32,
}

/// A city's re-key history: at most two versions are ever needed (the one in force and the one pending, or the previous one still being the
/// one a block at an earlier epoch is judged by). Every key ever named is kept reserved elsewhere (the node's `0xA0` rows), never re-assigned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CityKeyRecord {
    /// The newest re-key: pending until its `switch_epoch`, then in force.
    pub latest: KeyVersion,
    /// The re-key `latest` displaced while it was already in force; `None` if `latest` is the city's first, or replaced a pending one (whose
    /// key was never in force and is dropped from the record).
    pub previous: Option<KeyVersion>,
}

impl CityKeyRecord {
    /// **Seals a re-key** in `seal_epoch`: `current` is the city's record (`None` for a city never re-keyed). The revision must be EXACTLY the
    /// latest's + 1 (0 for no record; D-825 §2, DW-1054), so a replacement is always answerable and no batch can lock a city by jumping ahead. If `latest` is still PENDING at `seal_epoch` the new one REPLACES it (`previous` unchanged, clock restarted);
    /// otherwise `latest` was in force and becomes `previous`. A seal AT the switch epoch is not a replacement: the old re-key is already in force.
    pub fn apply(current: Option<&Self>, seal_epoch: u32, revision: u32, key: CityPublicKey) -> Result<Self, RekeyError> {
        let latest_revision = current.map_or(0, |r| r.latest.revision);
        if latest_revision.checked_add(1) != Some(revision) {
            return Err(RekeyError::RevisionNotNext { latest: latest_revision, got: revision });
        }
        let new = KeyVersion { revision, key, switch_epoch: switch_epoch(seal_epoch).ok_or(RekeyError::EpochOverflow)? };
        Ok(match current {
            None => Self { latest: new, previous: None },
            Some(r) if seal_epoch < r.latest.switch_epoch => Self { latest: new, previous: r.previous },
            Some(r) => Self { latest: new, previous: Some(r.latest) },
        })
    }

    /// The key in force at `epoch`, given the city's `base` key (revision 0).
    pub fn key_at(&self, epoch: u32, base: &CityPublicKey) -> CityPublicKey {
        self.version_at(epoch).map_or(*base, |v| v.key)
    }

    /// The revision in force at `epoch` (0 = the base key).
    pub fn revision_at(&self, epoch: u32) -> u32 {
        self.version_at(epoch).map_or(0, |v| v.revision)
    }

    /// Whether a re-key is PENDING at `epoch`: sealed, not yet in force. While it is, nothing moves on an award the old key signed (the freeze).
    pub fn pending_at(&self, epoch: u32) -> bool {
        epoch < self.latest.switch_epoch
    }

    fn version_at(&self, epoch: u32) -> Option<&KeyVersion> {
        if epoch >= self.latest.switch_epoch {
            return Some(&self.latest);
        }
        self.previous.as_ref().filter(|p| epoch >= p.switch_epoch)
    }
}

/// The revision in force at `epoch` for a city whose record is `record` (`None` = never re-keyed: 0).
pub fn revision_at(record: Option<&CityKeyRecord>, epoch: u32) -> u32 {
    record.map_or(0, |r| r.revision_at(epoch))
}

/// Whether the city is frozen at `epoch` (a re-key sealed and not yet in force).
pub fn pending_at(record: Option<&CityKeyRecord>, epoch: u32) -> bool {
    record.is_some_and(|r| r.pending_at(epoch))
}

/// **Whether an award is VOIDED**: it was registered under key revision `award_revision` and a higher revision `in_force_revision` is now in force
/// (D-812 item 6). Judged lazily, by whatever touches the award; there is no sweep.
pub fn voided(award_revision: u32, in_force_revision: u32) -> bool {
    award_revision < in_force_revision
}
