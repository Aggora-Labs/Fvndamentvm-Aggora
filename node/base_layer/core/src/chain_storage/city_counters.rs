// Copyright 2026. The AggoraCoin Project
//
// Story 2.7: **the frozen roster and `demurrage_in[city]`** (`design.md` §4.7, §5.2; FR6, FR19; D-9, D-16, D-19).
//
// Two things live here, and they have opposite write rules:
//
// * **The roster** (28,414 cities: `city_uid`, `admission_epoch`, `zone`, `agc_per_year`) is written **once, at genesis, in the
//   genesis batch, and by no path afterwards.** It is one row in its own table, so the write-once rule is one key that
//   is either absent or present: `write_genesis_roster` refuses a present one, and there is no other function in this
//   module that puts to, or deletes from, that table (a source scan in the tests holds the module to it). A reorg or a
//   rewind never touches it (the genesis is height 0 and is never rewound past).
// * **`demurrage_in[city]`** is a `u128` that **only rises**: `credit` adds, checked, and there is no function that
//   subtracts. A reorg does not subtract either: it *restores the before-image* the block's journal recorded, which is
//   the value the counter had before the block, byte for byte. The journal is one record per height (an empty one for a
//   block that credited nothing, as `nullifiers.rs` does, so a missing record is unambiguously a bug).
//
// **The city is the roster row.** A payment's `city` is the 0-based position of the city in
// `Resources/city-zone-roster.csv` (rows are in ascending `city_uid` order, which is what makes the position
// reproducible from the file alone, D-19).
//
// **Overflow headroom.** A counter is a `u128`; one credit is a `u64` (`owed` is 8 bytes on the wire). Reaching 2^128
// would take 2^64 credits of the largest possible `owed` into one city. At the sizing of `design.md` §9 (a billion
// wallets, 386 payments a second, *all* of them to one city, *all* at 2^64 - 1) that is 2^64 / 386 s, about 1.5 x 10^9
// years. `credit` still refuses rather than wrapping (a wrap would be a silent mint). The addition is
// `phase1_math::add_demurrage`, the one copy of the rule (NFR4); this module stores and journals it and does not
// re-implement it.
//
// ⛔ Every write goes through the `KvStore`s it is handed. Story 2.6b hands this *staged* tables, so none of it
// persists until the block's one atomic batch commits (`design.md` §5.2z).
use std::{
    collections::HashSet,
    sync::{Arc, OnceLock},
};

use serde::{Deserialize, Serialize};
use phase1_math::{Award, Treasury};
use sha2::{Digest, Sha256};

#[cfg(any(test, feature = "fault-injection"))]
use crate::chain_storage::kv::ChainStateLmdb;
#[cfg(test)]
use crate::chain_storage::kv::MemKvStore;
use crate::chain_storage::kv::{KvStore, StoreError};

/// The roster as committed: `Resources/city-zone-roster.csv` (Story 1.17, D-19), pulled in the way `k_table.bin` is.
const ROSTER_CSV: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../Resources/city-zone-roster.csv"
));
/// `Resources/city-zone-roster.csv.sha256`. The node refuses to start on any other bytes.
/// Story 1.26 (D-843): it was `977b2e9a59358e6e51f05eae28097748b31bb0e831adbee9a6ff70ff90e160ff` (Story 1.24: D-808, D-809), and `bbe5d4e4f12d6c7a5f569d5ad9a49218e40958e284097fe4929626eeca7e3152` before (D-806's 28,536 rows).
pub const ROSTER_SHA256: &str = "2e68c4d92a180771ba1e966f20e78688bf5b3e135184b0c2d5143fd34bf1b698";
/// The row count of the roster (D-808; 28,536 under D-806, 34,100 under D-9). Equal to `validation::payment::ROSTER_SIZE`, which a test holds it to.
pub const ROSTER_LEN: usize = 28_414;
/// The epoch a genesis city is admitted at: the genesis epoch. There is no late admission after D-9 (`design.md` §5.4).
pub const GENESIS_ADMISSION_EPOCH: u32 = 0;
/// One serialized roster record: `city_uid` (8) + `admission_epoch` (4) + `zone` (1) + `agc_per_year` (8), all big-endian.
/// Story 1.24 (D-809 item 7) added the amount (13 -> 21 bytes; the state's `FORMAT_VERSION` 13 refuses a store holding the old width).
const RECORD_BYTES: usize = 21;

/// The roster's one row, and the key under which its source hash is kept beside it.
const ROSTER_KEY: [u8; 1] = [0x00];
const ROSTER_HASH_KEY: [u8; 1] = [0x01];
/// A 1-byte key into the journal table, distinct from every height key (8 bytes): the tip height.
const META_TIP_HEIGHT: [u8; 1] = [0xFF];

#[derive(Debug, thiserror::Error)]
pub enum CityError {
    #[error("the embedded roster hashes to {found}, not the frozen {expected}: this build is not this chain")]
    RosterHashMismatch { expected: String, found: String },
    #[error("the roster is malformed: {0}")]
    RosterMalformed(String),
    #[error("the roster is already written: it is written once, at genesis, and by no path afterwards")]
    RosterAlreadyWritten,
    #[error("the store holds a roster that is not the frozen one ({0}): refused, never opened")]
    StoredRosterMismatch(String),
    #[error("the store holds a chain but no roster: a corrupt store")]
    RosterMissing,
    #[error("city {city} is not on the roster ({len} cities)")]
    CityNotInRoster { city: u32, len: usize },
    /// Story 10.4: the city is one a complete decision added, but its admission epoch has not come: it takes no credit before it.
    #[error("city {city} is admitted at epoch {admission_epoch}, after epoch {epoch}: it is not a destination yet")]
    CityNotYetAdmitted { city: u32, admission_epoch: u32, epoch: u32 },
    /// Story 10.5 (D-211): the city was removed by the Foundation's term decision; a spend naming it is refused (the wallet re-chooses).
    #[error("city {city} was removed by the Foundation's term decision at epoch {removed_epoch}: it is no longer a destination (epoch {epoch})")]
    CityRemoved { city: u32, removed_epoch: u32, epoch: u32 },
    #[error("the counter of city {city} would pass 2^128: refused rather than wrapped")]
    CounterOverflow { city: u32 },
    #[error("credit called with no open block; call begin_block first")]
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
    #[error("a city row is {0} bytes, not {ROW_BYTES} (or {REMOVED_ROW_BYTES} for a removed city)")]
    CorruptCounter(usize),
    #[error("a city row carries an invalid epoch flag {0}")]
    CorruptEpochFlag(u8),
    #[error("{0}")]
    Rule(&'static str),
    #[error("the term decision store is unreadable or inconsistent: {0}")]
    Terms(String),
    #[error("storage error: {0}")]
    Store(#[from] StoreError),
    #[error("(de)serialisation error: {0}")]
    Serde(String),
}

/// Story 10.5: what [`CityCounters::apply_removals`] did with one removal of a decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemovalOutcome {
    /// The city carries `removed_epoch = boundary` from now on.
    Removed { city: u32 },
    /// The removal was not applicable (I19): the rest of the decision applied and the city carries on.
    Skipped { city: u32, why: SkipReason },
}

/// Why a removal was skipped. None of them is a reason to refuse the decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipReason {
    /// The city has encumbrance at the boundary: a worker with claimed, unpaid work is never stranded (`mechanisms.md` §3 item 8 (b)).
    Encumbered,
    /// The id is on no live roster at the boundary (a never-added id, or one added later).
    NotOnTheRoster,
    /// An earlier decision removed it already (the flag is permanent).
    AlreadyRemoved,
}

/// One roster entry: all that consensus state keeps about a city besides its counters. **Write-once** (D-16).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CityRecord {
    pub city_uid: u64,
    pub admission_epoch: u32,
    /// The zone (`Z1 = 0 .. Z5 = 4`), D-809's ladder on the city's region population. ⛔ Since Story 1.24 it does NOT set the city's
    /// rate (the 9 % country cap scales a capped country's cities): it is kept as the roster's evidence and for display.
    pub zone: u8,
    /// **The city's own frozen genesis amount, whole AGC a year** (the roster's `agc_per_year`, Story 1.24, D-809 item 7). A consensus
    /// input under `ROSTER_SHA256`. `0` for a city a decision ADDED (it has no genesis rate: it accrues only by a decision, D-215 item 2).
    pub agc_per_year: u64,
}

impl CityRecord {
    /// The city's genesis rate in base units a year (`agc_per_year × COIN`): what `phase1_math::Treasury::new` and
    /// `phase1_math::entitlement` take, and what an undecided term (and the ceiling, for a city a decision removes) reads.
    pub fn genesis_rate(&self) -> u128 {
        u128::from(self.agc_per_year) * phase1_math::COIN
    }
}

/// The parsed roster, in file order: position is the city id.
#[derive(Debug, PartialEq, Eq)]
pub struct Roster {
    records: Vec<CityRecord>,
}

impl Roster {
    /// The roster this build embeds, verified against `ROSTER_SHA256` **before anything is parsed** and parsed once per
    /// process (every state a process opens shares it).
    pub fn frozen() -> Result<Arc<Roster>, CityError> {
        /// The failure, cached in a form that can be cloned out again with its variant intact.
        #[derive(Clone)]
        enum Failure {
            Hash { found: String },
            Malformed(String),
        }
        static ROSTER: OnceLock<Result<Arc<Roster>, Failure>> = OnceLock::new();
        ROSTER
            .get_or_init(|| {
                Roster::verify_and_parse(ROSTER_CSV).map(Arc::new).map_err(|e| match e {
                    CityError::RosterHashMismatch { found, .. } => Failure::Hash { found },
                    other => Failure::Malformed(other.to_string()),
                })
            })
            .clone()
            .map_err(|f| match f {
                Failure::Hash { found } => CityError::RosterHashMismatch {
                    expected: ROSTER_SHA256.into(),
                    found,
                },
                Failure::Malformed(m) => CityError::RosterMalformed(m),
            })
    }

    /// Checks `csv` against `ROSTER_SHA256` and only then parses it: bytes that are not the frozen roster are refused
    /// before a single row is read. `frozen` is this over the embedded file.
    pub fn verify_and_parse(csv: &str) -> Result<Roster, CityError> {
        let found = hex::encode(Sha256::digest(csv.as_bytes()));
        if found != ROSTER_SHA256 {
            return Err(CityError::RosterHashMismatch {
                expected: ROSTER_SHA256.into(),
                found,
            });
        }
        Roster::parse(csv)
    }

    /// Parses the roster CSV: `city_index,city_uid,name,country_iso2,latitude,longitude,population,zone,agc_per_year` (D-807: the
    /// lean chain file; everything else about a city is the social layer's). `city_uid`, `zone` and `agc_per_year` are kept (the
    /// amount is the city's genesis rate, Story 1.24), and `city_index` must equal the row position; the rest of the row is the
    /// file's own evidence. A row with no positive whole `agc_per_year` is refused.
    pub fn parse(csv: &str) -> Result<Roster, CityError> {
        let mut lines = csv.lines();
        let header = lines.next().ok_or_else(|| CityError::RosterMalformed("empty".into()))?;
        let cols = split_csv_line(header);
        if cols.first().map(String::as_str) != Some("city_index") ||
            cols.get(1).map(String::as_str) != Some("city_uid") ||
            cols.get(7).map(String::as_str) != Some("zone") ||
            cols.get(8).map(String::as_str) != Some("agc_per_year")
        {
            return Err(CityError::RosterMalformed(format!("unexpected header: {header}")));
        }
        // Story 1.24: a numeric field is ASCII digits only (Rust's integer parse accepts a leading '+', which is not the file's form).
        let digits = |n: usize, what: &str, v: &str| -> Result<(), CityError> {
            if v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()) {
                return Err(CityError::RosterMalformed(format!("row {n}: bad {what} {v:?}")));
            }
            Ok(())
        };
        let mut records: Vec<CityRecord> = Vec::with_capacity(ROSTER_LEN);
        for (n, line) in lines.enumerate() {
            let f = split_csv_line(line);
            if f.len() != cols.len() || f.len() != 9 {
                return Err(CityError::RosterMalformed(format!(
                    "row {n}: {} fields, expected {}",
                    f.len(),
                    cols.len()
                )));
            }
            digits(n, "city_index", &f[0])?;
            digits(n, "city_uid", &f[1])?;
            digits(n, "agc_per_year", &f[8])?;
            if f[0].parse::<usize>().ok() != Some(n) {
                return Err(CityError::RosterMalformed(format!(
                    "row {n}: city_index {} is not the row position",
                    f[0]
                )));
            }
            let city_uid: u64 = f[1]
                .parse()
                .map_err(|_| CityError::RosterMalformed(format!("row {n}: bad city_uid {}", f[1])))?;
            if records.last().is_some_and(|prev| prev.city_uid >= city_uid) {
                return Err(CityError::RosterMalformed(format!(
                    "row {n}: city_uid {city_uid} not strictly ascending"
                )));
            }
            let zone = match f[7].as_str() {
                "Z1" => 0,
                "Z2" => 1,
                "Z3" => 2,
                "Z4" => 3,
                "Z5" => 4,
                other => return Err(CityError::RosterMalformed(format!("row {n}: unknown zone {other}"))),
            };
            let agc_per_year: u64 = f[8]
                .parse()
                .ok()
                .filter(|&a| a > 0)
                .ok_or_else(|| CityError::RosterMalformed(format!("row {n}: bad or missing agc_per_year {:?}", f[8])))?;
            records.push(CityRecord {
                city_uid,
                admission_epoch: GENESIS_ADMISSION_EPOCH,
                zone,
                agc_per_year,
            });
        }
        if records.len() != ROSTER_LEN {
            return Err(CityError::RosterMalformed(format!(
                "{} cities, expected {ROSTER_LEN}",
                records.len()
            )));
        }
        Ok(Roster { records })
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    pub fn get(&self, city: u32) -> Option<&CityRecord> {
        self.records.get(city as usize)
    }

    pub fn iter(&self) -> impl Iterator<Item = &CityRecord> {
        self.records.iter()
    }

    /// The bytes the roster row holds: every record, in order, fixed width.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.records.len() * RECORD_BYTES);
        for r in &self.records {
            out.extend_from_slice(&r.city_uid.to_be_bytes());
            out.extend_from_slice(&r.admission_epoch.to_be_bytes());
            out.push(r.zone);
            out.extend_from_slice(&r.agc_per_year.to_be_bytes());
        }
        out
    }

    /// The stored row read back. Story 1.24: refused unless it holds exactly `ROSTER_LEN` records of `RECORD_BYTES` (a pre-1.24 store's 13-byte
    /// records are refused, not misread), each with a zone below 5 and a positive amount, the same rules `parse` applies.
    pub fn decode(bytes: &[u8]) -> Result<Roster, CityError> {
        if bytes.len() % RECORD_BYTES != 0 {
            return Err(CityError::RosterMalformed(format!(
                "{} bytes is not a whole number of records",
                bytes.len()
            )));
        }
        if bytes.len() / RECORD_BYTES != ROSTER_LEN {
            return Err(CityError::RosterMalformed(format!(
                "{} records, expected {ROSTER_LEN}",
                bytes.len() / RECORD_BYTES
            )));
        }
        let records: Vec<CityRecord> = bytes
            .chunks_exact(RECORD_BYTES)
            .map(|c| CityRecord {
                city_uid: u64::from_be_bytes(c[0..8].try_into().expect("8 bytes")),
                admission_epoch: u32::from_be_bytes(c[8..12].try_into().expect("4 bytes")),
                zone: c[12],
                agc_per_year: u64::from_be_bytes(c[13..21].try_into().expect("8 bytes")),
            })
            .collect();
        if let Some((n, r)) = records.iter().enumerate().find(|(_, r)| r.zone > 4 || r.agc_per_year == 0) {
            return Err(CityError::RosterMalformed(format!(
                "record {n}: zone {} / agc_per_year {} (a zone below 5 and a positive amount)",
                r.zone, r.agc_per_year
            )));
        }
        Ok(Roster { records })
    }
}

/// A minimal RFC-4180 line splitter: quoted fields, commas inside quotes, `""` as an escaped quote (a city name
/// may carry a literal comma: one does in D-806's roster, which is why `split(',')` would silently misparse the file).
fn split_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    cur.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                cur.push(c);
            }
        } else if c == '"' {
            in_quotes = true;
        } else if c == ',' {
            fields.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    fields.push(cur);
    fields
}

fn city_key(city: u32) -> [u8; 4] {
    city.to_be_bytes()
}

fn height_key(h: u64) -> [u8; 8] {
    h.to_be_bytes()
}

/// One city's whole row: seven `u128`s, then a presence byte and the `u32` of `cap_epoch`, all big-endian.
const ROW_BYTES: usize = 7 * 16 + 1 + 4;
/// Where the epoch's presence byte sits (after the seven counters).
const FLAG_AT: usize = 7 * 16;
/// **Story 10.5: a REMOVED city's row is `ROW_BYTES` plus the 4-byte removal epoch.** The length IS the flag, so a city that was never removed keeps
/// the byte-for-byte row it had before this story (an empty decision store changes no byte of any snapshot, D-214) and one state has one encoding.
const REMOVED_ROW_BYTES: usize = ROW_BYTES + 4;

/// Everything consensus state keeps about a city besides its roster record (`design.md` §5.2, §5.2a). **Every field only
/// ever rises or is assigned at an epoch boundary; none is ever decremented.** `available` is derived, never stored.
/// An absent row is the default (all zero, no epoch opened).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CityState {
    /// Mechanism 2 adds to it.
    pub demurrage_in: u128,
    /// Mechanism 3 adds to it, on every release.
    pub outflow: u128,
    /// D-44: adds the award total, at claim.
    pub encumbered_total: u128,
    /// D-44: adds on every release and on settlement of a remainder (expiry, cancellation).
    pub disencumbered_total: u128,
    /// D-51: the cap measured at the epoch boundary and frozen for the epoch.
    pub epoch_cap: u128,
    /// D-51: how much has moved treasury -> WIPF so far in `cap_epoch`.
    pub claimed_in_epoch: u128,
    /// D-51: the epoch last opened.
    pub cap_epoch: Option<u32>,
    /// Story 5.4 (D-13, D-52): the part of `outflow` charged to the zone-deposit entitlement, i.e. the coins this city has
    /// MINTED. `outflow - minted` is the part charged to collected demurrage, drawn first. Only rises, on a release.
    pub minted: u128,
    /// **Story 10.5 (D-211, D-215 item 3 (i)): the epoch the Foundation's term decision REMOVED this city, a PERMANENT flag**, written once, at
    /// the end of the epoch before the boundary (`apply_removals`), and never cleared except by a rewind (the journal restores the row). From it
    /// no claim, sync, release or cancel is accepted on the city, a spend naming it is refused, and it accrues nothing more. Its counters stay
    /// readable. `None` for every city that was not removed.
    ///
    /// ⛔ `#[serde(skip)]`: the field is NOT in the journal's bincode of a row, so a chain that never removes a city writes exactly the journal
    /// bytes it wrote before this story (an empty decision store changes no byte of any snapshot, D-214). The before-image of a row that WAS removed
    /// is journaled in a trailer instead (`encode_journal`).
    #[serde(skip)]
    pub removed_epoch: Option<u32>,
}

impl CityState {
    fn encode(&self) -> Vec<u8> {
        let mut out = vec![0u8; ROW_BYTES];
        let fields = [
            self.demurrage_in,
            self.outflow,
            self.encumbered_total,
            self.disencumbered_total,
            self.epoch_cap,
            self.claimed_in_epoch,
            self.minted,
        ];
        for (i, f) in fields.iter().enumerate() {
            out[i * 16..(i + 1) * 16].copy_from_slice(&f.to_be_bytes());
        }
        if let Some(e) = self.cap_epoch {
            out[FLAG_AT] = 1;
            out[FLAG_AT + 1..FLAG_AT + 5].copy_from_slice(&e.to_be_bytes());
        }
        if let Some(e) = self.removed_epoch {
            out.extend_from_slice(&e.to_be_bytes());
        }
        out
    }

    fn decode(bytes: &[u8]) -> Result<Self, CityError> {
        if bytes.len() != ROW_BYTES && bytes.len() != REMOVED_ROW_BYTES {
            return Err(CityError::CorruptCounter(bytes.len()));
        }
        let u = |i: usize| u128::from_be_bytes(bytes[i * 16..(i + 1) * 16].try_into().expect("16 bytes"));
        // One state, one encoding: an absent epoch carries zero bytes, so no two stored rows decode to the same state.
        let cap_epoch = match bytes[FLAG_AT] {
            0 if bytes[FLAG_AT + 1..FLAG_AT + 5] == [0u8; 4] => None,
            0 => return Err(CityError::CorruptEpochFlag(0)),
            1 => Some(u32::from_be_bytes(bytes[FLAG_AT + 1..FLAG_AT + 5].try_into().expect("4 bytes"))),
            other => return Err(CityError::CorruptEpochFlag(other)),
        };
        let removed_epoch = (bytes.len() == REMOVED_ROW_BYTES)
            .then(|| u32::from_be_bytes(bytes[ROW_BYTES..].try_into().expect("4 bytes")));
        Ok(CityState {
            removed_epoch,
            demurrage_in: u(0),
            outflow: u(1),
            encumbered_total: u(2),
            disencumbered_total: u(3),
            epoch_cap: u(4),
            claimed_in_epoch: u(5),
            cap_epoch,
            minted: u(6),
        })
    }

    /// The reference model's view of this city. `phase1_math::Treasury` is the one copy of every rule (NFR4).
    pub(crate) fn treasury(&self, record: &CityRecord) -> Treasury {
        let mut t = Treasury::new(record.genesis_rate(), record.admission_epoch);
        t.demurrage_in = self.demurrage_in;
        t.outflow = self.outflow;
        t.minted = self.minted;
        t.encumbered_total = self.encumbered_total;
        t.disencumbered_total = self.disencumbered_total;
        t.cap_epoch = self.cap_epoch;
        t.epoch_cap = self.epoch_cap;
        t.claimed_in_epoch = self.claimed_in_epoch;
        t
    }

    fn from_treasury(t: &Treasury) -> Self {
        CityState {
            demurrage_in: t.demurrage_in,
            outflow: t.outflow,
            minted: t.minted,
            encumbered_total: t.encumbered_total,
            disencumbered_total: t.disencumbered_total,
            epoch_cap: t.epoch_cap,
            claimed_in_epoch: t.claimed_in_epoch,
            cap_epoch: t.cap_epoch,
            // The model knows nothing of a removal: the row's own flag is carried across by `apply`.
            removed_epoch: None,
        }
    }
}

/// **A block's journal record**: the bincode of its `(city, before-image)` list, in which a row's `removed_epoch` is not a field (it is skipped, so a
/// chain without a removal journals the bytes it always did), then, ONLY if some before-image belongs to an already-removed city, a trailer
/// `Vec<(city, removed_epoch)>` that restores the flag on a rewind. A block that sets the flag needs no trailer: the before-image has none, and a
/// restored row without a flag is the row as it was.
fn encode_journal(pending: &[(u32, CityState)]) -> Result<Vec<u8>, CityError> {
    let mut out = ser(&pending)?;
    let trailer: Vec<(u32, u32)> = pending.iter().filter_map(|(c, row)| row.removed_epoch.map(|e| (*c, e))).collect();
    if !trailer.is_empty() {
        out.extend_from_slice(&ser(&trailer)?);
    }
    Ok(out)
}

/// The inverse of [`encode_journal`]. A trailer that names a city the list does not hold, or bytes after the trailer, are a corrupt journal.
fn decode_journal(bytes: &[u8]) -> Result<Vec<(u32, CityState)>, CityError> {
    let mut rest = bytes;
    let mut rows: Vec<(u32, CityState)> =
        bincode::deserialize_from(&mut rest).map_err(|e| CityError::Serde(e.to_string()))?;
    if !rest.is_empty() {
        let trailer: Vec<(u32, u32)> = bincode::deserialize_from(&mut rest).map_err(|e| CityError::Serde(e.to_string()))?;
        if !rest.is_empty() {
            return Err(CityError::Serde("a city journal record has bytes after its trailer".into()));
        }
        for (city, epoch) in trailer {
            let row = rows
                .iter_mut()
                .find(|(c, _)| *c == city)
                .ok_or_else(|| CityError::Serde(format!("a city journal trailer names city {city}, which the record does not hold")))?;
            row.1.removed_epoch = Some(epoch);
        }
    }
    Ok(rows)
}

fn ser<T: Serialize + ?Sized>(v: &T) -> Result<Vec<u8>, CityError> {
    bincode::serialize(v).map_err(|e| CityError::Serde(e.to_string()))
}

/// **Story 16.24: a city's key situation at an epoch** (`CityCounters::key_status`): the revision in force (0 = the genesis or added key) and whether a
/// re-key is sealed and not yet in force.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyStatus {
    pub revision: u32,
    pub pending: bool,
}

/// The roster and the 28,414 `demurrage_in` counters, over three stores.
pub struct CityCounters {
    roster_store: Box<dyn KvStore>,
    counters: Box<dyn KvStore>,
    journal: Box<dyn KvStore>,
    /// `None` until the genesis writes it (a store holding no chain).
    roster: Option<Arc<Roster>>,
    tip_height: Option<u64>,
    open_height: Option<u64>,
    /// The before-image of each counter this open block has touched, first touch only, in order.
    pending: Vec<(u32, CityState)>,
    /// The cities in `pending`, so the first-touch test is O(1) (a block can credit 46,296 payments into 28,414
    /// cities).
    touched: HashSet<u32>,
    /// Story 9.1 (`mechanisms.md` §5 item 10): the cities this open block CREDITED (a non-zero `credit`): what "a block touches a
    /// city" means. Lazy expiry prunes only these cities' award rows.
    credited: std::collections::BTreeSet<u32>,
    /// Story 10.3: where a city's term decisions are read from (the Foundation table, Story 10.2's store). `None` = the genesis schedule
    /// for every city, which is every engine that never sees a Foundation (the in-memory test engines).
    terms: Option<std::rc::Rc<crate::chain_storage::term_resolver::TermResolver>>,
}

impl CityCounters {
    /// Opens over the three stores. **Verifies the roster at every start** (Story 1.17): the embedded CSV must hash to
    /// `ROSTER_SHA256`, and a roster already in the store must be byte-identical to it. A store that holds a chain and
    /// no roster is refused.
    pub fn from_stores(
        roster_store: Box<dyn KvStore>,
        counters: Box<dyn KvStore>,
        journal: Box<dyn KvStore>,
    ) -> Result<Self, CityError> {
        let frozen = Roster::frozen()?;
        let tip_height = match journal.get(&META_TIP_HEIGHT)? {
            Some(b) => {
                Some(u64::from_be_bytes(b.try_into().map_err(|_| {
                    StoreError::Backend("city journal tip was not 8 bytes".into())
                })?))
            },
            None => None,
        };
        let roster = match roster_store.get(&ROSTER_KEY)? {
            Some(stored) => {
                if stored != frozen.encode() {
                    return Err(CityError::StoredRosterMismatch(
                        "its bytes differ from the embedded roster".into(),
                    ));
                }
                let hash = roster_store.get(&ROSTER_HASH_KEY)?.unwrap_or_default();
                if hash != hex::decode(ROSTER_SHA256).expect("a constant hex string") {
                    return Err(CityError::StoredRosterMismatch(
                        "its recorded source hash differs".into(),
                    ));
                }
                Some(frozen)
            },
            None if tip_height.is_some() => return Err(CityError::RosterMissing),
            None => None,
        };
        Ok(CityCounters {
            roster_store,
            counters,
            journal,
            roster,
            tip_height,
            open_height: None,
            pending: Vec::new(),
            touched: HashSet::new(),
            credited: std::collections::BTreeSet::new(),
            terms: None,
        })
    }

    /// Story 10.3: gives this engine the resolver that reads term decisions (a read-only view of the Foundation table). Call once at open.
    pub fn set_term_source(&mut self, resolver: crate::chain_storage::term_resolver::TermResolver) {
        self.terms = Some(std::rc::Rc::new(resolver));
    }

    /// Story 10.4: the shared resolver, for the key table (`CityKeys::set_term_source`): one reader of the decision store for counters and keys.
    pub(crate) fn term_source(&self) -> Option<std::rc::Rc<crate::chain_storage::term_resolver::TermResolver>> {
        self.terms.clone()
    }

    /// Story 10.3: every complete term decision, resolved once (a loop over the roster calls this once, then `treasury_with`). Empty where no
    /// term source is set. `Err` where a source is set and the roster is missing: never a silent fall back to the genesis schedule.
    pub(crate) fn term_tables(&self) -> Result<crate::chain_storage::term_resolver::Tables, CityError> {
        match (&self.terms, &self.roster) {
            (Some(t), Some(roster)) => t.tables(roster),
            (Some(_), None) => Err(CityError::Terms("a term source is set but the roster is missing".into())),
            (None, _) => Ok(crate::chain_storage::term_resolver::Tables::none()),
        }
    }

    /// Story 10.3: `city`'s schedule across terms (the empty schedule, the genesis one, where no decision is stored).
    pub(crate) fn schedule_of(&self, city: u32) -> Result<phase1_math::TermSchedule, CityError> {
        self.schedule_for(&self.term_tables()?, city, &self.state(city)?)
    }

    /// **Tests only**: a fresh engine over three in-memory stores.
    #[cfg(test)]
    pub fn in_memory() -> Self {
        Self::from_stores(
            Box::new(MemKvStore::new()),
            Box::new(MemKvStore::new()),
            Box::new(MemKvStore::new()),
        )
        .expect("a fresh in-memory store holds nothing to refuse")
    }

    /// **Tests only**: city 0's genesis rate in base units a year (its own frozen `agc_per_year`, Story 1.24), for model cross-checks.
    #[cfg(test)]
    pub fn in_memory_rate_of_city0() -> u128 {
        Roster::frozen().expect("the frozen roster").get(0).expect("city 0").genesis_rate()
    }

    #[cfg(any(test, feature = "fault-injection"))]
    pub fn from_lmdb_env(env: &ChainStateLmdb) -> Result<Self, CityError> {
        Self::from_stores(
            Box::new(env.city_roster.clone()),
            Box::new(env.city_counters.clone()),
            Box::new(env.city_journal.clone()),
        )
    }

    pub fn tip_height(&self) -> Option<u64> {
        self.tip_height
    }

    pub fn roster(&self) -> Option<&Roster> {
        self.roster.as_deref()
    }

    /// **The one write to the roster table, anywhere** (D-16): the roster, with the hash of the file it came from,
    /// written if and only if the table holds none. Called once, by the genesis, inside the genesis batch.
    pub fn write_genesis_roster(&mut self) -> Result<(), CityError> {
        if self.roster.is_some() || self.roster_store.get(&ROSTER_KEY)?.is_some() {
            return Err(CityError::RosterAlreadyWritten);
        }
        let frozen = Roster::frozen()?;
        self.roster_store.put(&ROSTER_KEY, &frozen.encode())?;
        self.roster_store.put(
            &ROSTER_HASH_KEY,
            &hex::decode(ROSTER_SHA256).expect("a constant hex string"),
        )?;
        self.roster = Some(frozen);
        Ok(())
    }

    /// `demurrage_in[city]`: the sum of every `owed` credited to it on the current chain. Zero for a city never
    /// credited.
    pub fn demurrage_in(&self, city: u32) -> Result<u128, CityError> {
        Ok(self.state(city)?.demurrage_in)
    }

    /// A city's whole row (all zero for a city never touched).
    pub fn state(&self, city: u32) -> Result<CityState, CityError> {
        self.check_live(city)?;
        self.row(city)
    }

    /// **Story 10.4: the LIVE roster's length**: the genesis roster plus every city a complete decision added (whether or not its admission epoch
    /// has come). A pure function of the decision store, so it rewinds with it.
    pub fn live_len(&self) -> Result<usize, CityError> {
        Ok(self.roster_len() + self.term_tables()?.added().len())
    }

    /// Story 10.4: `Ok` if `city` is on the live roster: below the genesis length, or added by a complete decision. The genesis path reads no store.
    fn check_live(&self, city: u32) -> Result<(), CityError> {
        let genesis = self.roster_len();
        if (city as usize) < genesis {
            return Ok(());
        }
        let tables = self.term_tables()?;
        if tables.added_city(city).is_some() {
            Ok(())
        } else {
            Err(CityError::CityNotInRoster { city, len: genesis + tables.added().len() })
        }
    }

    /// **Story 10.4: is `city` a valid destination at `epoch`?** A genesis city always; an added city from its admission epoch and not before
    /// (`CityNotYetAdmitted`); any other id is `CityNotInRoster`. The one membership rule, so the payment check, the credit and the tests agree.
    pub fn member_at(&self, city: u32, epoch: u32) -> Result<(), CityError> {
        let genesis = self.roster_len();
        if (city as usize) < genesis {
            return Ok(());
        }
        self.member_at_in(&self.term_tables()?, city, epoch)
    }

    /// `member_at` under tables the caller resolved once (a block's payments resolve them once).
    pub(crate) fn member_at_in(
        &self,
        tables: &crate::chain_storage::term_resolver::Tables,
        city: u32,
        epoch: u32,
    ) -> Result<(), CityError> {
        let genesis = self.roster_len();
        if (city as usize) < genesis {
            return Ok(());
        }
        match tables.added_city(city) {
            Some(a) if a.boundary <= epoch => Ok(()),
            Some(a) => Err(CityError::CityNotYetAdmitted { city, admission_epoch: a.boundary, epoch }),
            None => Err(CityError::CityNotInRoster { city, len: genesis + tables.added().len() }),
        }
    }

    /// Story 10.4: `true` if `city` is a valid destination at `epoch` (genesis, or added and admitted); `false` for an id on no roster or admitted
    /// later; `Err` only for a store that cannot be read.
    pub fn is_live_at(&self, city: u32, epoch: u32) -> Result<bool, CityError> {
        match self.member_at(city, epoch) {
            Ok(()) => Ok(true),
            Err(CityError::CityNotInRoster { .. } | CityError::CityNotYetAdmitted { .. }) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Story 10.4: the record of `city` under `tables`: its roster row, or the zone and admission epoch its decision gave it (an added city has
    /// no roster row: `city_uid` 0).
    pub(crate) fn record_with(
        &self,
        city: u32,
        tables: &crate::chain_storage::term_resolver::Tables,
    ) -> Result<CityRecord, CityError> {
        if let Some(r) = self.roster.as_ref().and_then(|r| r.get(city)) {
            return Ok(*r);
        }
        match tables.added_city(city) {
            // An added city has no genesis rate (0): its schedule is `TermSchedule::added`, whose undecided term accrues zero (D-215 item 2).
            Some(a) => Ok(CityRecord { city_uid: 0, admission_epoch: a.boundary, zone: a.zone, agc_per_year: 0 }),
            None => Err(CityError::CityNotInRoster { city, len: self.roster_len() + tables.added().len() }),
        }
    }

    /// **Story 10.5: the epoch the Foundation removed `city`**, `None` if it was not. Its counters stay readable after it (I20).
    pub fn removed_epoch(&self, city: u32) -> Result<Option<u32>, CityError> {
        Ok(self.state(city)?.removed_epoch)
    }

    /// **Story 10.5 (I21, D-211): is `city` still a destination at `epoch`?** `Err(CityRemoved)` from the removal epoch on. A genesis city that was
    /// never removed costs one row read (a payment's `credit_at` reads the same row next), an id that is not on the genesis roster none: an
    /// added city can be removed too, so it is read when the live roster has it. Membership is [`member_at`](Self::member_at)'s, and this is the
    /// refusal that follows it.
    pub fn check_not_removed(&self, city: u32, epoch: u32) -> Result<(), CityError> {
        if (city as usize) >= self.roster_len() {
            match self.check_live(city) {
                Ok(()) => {},
                // Only "on no roster" is a verdict that leaves nothing to refuse here (membership is `member_at`'s); a store error is propagated.
                Err(CityError::CityNotInRoster { .. }) => return Ok(()),
                Err(e) => return Err(e),
            }
        }
        match self.row(city)?.removed_epoch {
            Some(removed_epoch) if removed_epoch <= epoch => Err(CityError::CityRemoved { city, removed_epoch, epoch }),
            _ => Ok(()),
        }
    }

    /// **Story 10.5 (I18): the new-award freeze.** `true` if the Foundation's latest seal for the next term boundary names `city` for removal.
    /// `false` where no term source is set (every engine that never sees a Foundation).
    pub fn named_for_removal(&self, city: u32, epoch: u32) -> Result<bool, CityError> {
        match &self.terms {
            Some(t) => t.named_for_removal(city, epoch),
            None => Ok(false),
        }
    }

    /// **Story 16.24 (D-812): the city's key revision in force at `epoch`, and whether a re-key is PENDING (sealed, not yet in force).** One row read
    /// through the shared resolver; `(0, false)` where no term source is set or the city was never re-keyed. ⛔ An unreadable store is `Err`.
    pub fn key_status(&self, city: u32, epoch: u32) -> Result<KeyStatus, CityError> {
        let record = match &self.terms {
            Some(t) => t.key_record(city)?,
            None => None,
        };
        Ok(KeyStatus {
            revision: phase1_math::rekey::revision_at(record.as_ref(), epoch),
            pending: phase1_math::rekey::pending_at(record.as_ref(), epoch),
        })
    }

    /// **Story 10.5 (I19, I20): applies the removals of the complete decision for `boundary`, as a flag on each city's row, in the open block.**
    /// Called once, by the LAST block of the epoch before the boundary, when every award of the epoch is in: that is "the boundary" for the
    /// encumbrance test, and from the next block (the first of the boundary's epoch) the city is removed. For each removal, in the decision's
    /// order: a city that is not on the live roster at `boundary` or is already removed is skipped, one with encumbrance (`encumbered(city)`,
    /// the award store's read-only test: an award unsettled and not expired at the boundary; an expired-but-unpruned one counts as zero, D-215
    /// item 3 (ii)) is SKIPPED, and every other is removed (`removed_epoch = boundary`). ⛔ **A skipped removal is never a reason to refuse
    /// anything**: the rest applies and the city carries on. The work is the decision's own removal list, bounded by `TERM_SEAL_MAX_BYTES` and
    /// paid for by the Foundation's fee: no sweep (I-10). Returns what was done, in order.
    pub fn apply_removals(
        &mut self,
        boundary: u32,
        mut encumbered: impl FnMut(u32) -> Result<bool, CityError>,
    ) -> Result<Vec<RemovalOutcome>, CityError> {
        self.open_height.ok_or(CityError::NoOpenBlock)?;
        let tables = self.term_tables()?;
        let Some(removals) = tables.removals_at(boundary) else { return Ok(Vec::new()) };
        let mut out = Vec::with_capacity(removals.len());
        for r in removals {
            let city = r.city;
            match self.member_at_in(&tables, city, boundary) {
                Ok(()) => {},
                // Only a roster miss is a skip; any other error (a store fault) must not be read as one, or nodes would disagree and fork.
                Err(CityError::CityNotInRoster { .. } | CityError::CityNotYetAdmitted { .. }) => {
                    out.push(RemovalOutcome::Skipped { city, why: SkipReason::NotOnTheRoster });
                    continue;
                },
                Err(e) => return Err(e),
            }
            let before = self.row(city)?;
            if before.removed_epoch.is_some() {
                out.push(RemovalOutcome::Skipped { city, why: SkipReason::AlreadyRemoved });
                continue;
            }
            if encumbered(city)? {
                out.push(RemovalOutcome::Skipped { city, why: SkipReason::Encumbered });
                continue;
            }
            let after = CityState { removed_epoch: Some(boundary), ..before };
            self.put_state(city, before, after)?;
            out.push(RemovalOutcome::Removed { city });
        }
        Ok(out)
    }

    /// `available(city)` at `epoch_now` (§5.2): derived on every call, never stored.
    pub fn available(&self, city: u32, epoch_now: u32) -> Result<u128, CityError> {
        let t = self.treasury_of(city)?;
        t.try_available(epoch_now).map_err(CityError::Rule)
    }

    fn roster_len(&self) -> usize {
        self.roster.as_ref().map_or(0, |r| r.len())
    }

    fn row(&self, city: u32) -> Result<CityState, CityError> {
        match self.counters.get(&city_key(city))? {
            Some(b) => CityState::decode(&b),
            None => Ok(CityState::default()),
        }
    }

    fn treasury_of(&self, city: u32) -> Result<Treasury, CityError> {
        let state = self.state(city)?;
        self.treasury_from(city, &state)
    }

    /// The model's view of `city` under `state`, its entitlement resolved across terms (Story 10.3): the one way a Treasury is opened.
    pub(crate) fn treasury_from(&self, city: u32, state: &CityState) -> Result<Treasury, CityError> {
        self.treasury_with(city, state, &self.term_tables()?)
    }

    /// `treasury_from` under tables the caller resolved once (`term_tables`): the form a loop over the roster uses.
    pub(crate) fn treasury_with(
        &self,
        city: u32,
        state: &CityState,
        tables: &crate::chain_storage::term_resolver::Tables,
    ) -> Result<Treasury, CityError> {
        let record = self.record_with(city, tables)?;
        Ok(state.treasury(&record).with_schedule(self.schedule_for(tables, city, state)?))
    }

    /// **Story 10.5: `city`'s schedule under `state`**: the decisions' schedule, cut at the epoch the Foundation removed the city (a removed city
    /// accrues nothing more, a permanent flag). The one way a schedule is opened for a city that has a row (`treasury_with`, `mint::total_accrued`).
    pub(crate) fn schedule_for(
        &self,
        tables: &crate::chain_storage::term_resolver::Tables,
        city: u32,
        state: &CityState,
    ) -> Result<phase1_math::TermSchedule, CityError> {
        Ok(crate::chain_storage::term_resolver::TermResolver::schedule_in(tables, city)?.with_removed(state.removed_epoch))
    }

    /// The one write of a city row (with `rollback_to`'s restore): journals the before-image on first touch in the block.
    fn put_state(&mut self, city: u32, before: CityState, after: CityState) -> Result<(), CityError> {
        if self.touched.insert(city) {
            self.pending.push((city, before));
        }
        self.counters.put(&city_key(city), &after.encode())?;
        Ok(())
    }

    /// Test-only: overwrite a city row with a deliberately inconsistent state, so the audits can be shown to catch it.
    #[cfg(test)]
    pub(crate) fn tamper_state(&mut self, city: u32, f: impl FnOnce(&mut CityState)) {
        let before = self.state(city).unwrap();
        let mut after = before.clone();
        f(&mut after);
        self.put_state(city, before, after).unwrap();
    }

    /// Runs one rule of the reference model against `city`'s row. On `Err` nothing is written. The model is applied to a
    /// copy, so a rule that fails part-way cannot leave a half-moved row.
    fn apply<R>(
        &mut self,
        city: u32,
        rule: impl FnOnce(&mut Treasury) -> Result<R, &'static str>,
    ) -> Result<R, CityError> {
        self.apply_checked(city, false, rule)
    }

    /// **Story 10.5 (I20): `apply` for an operation a REMOVED city does not take**: a claim, a sync, a release, a cancellation or an item's fee. A
    /// city the Foundation removed accepts none of them, from its removal epoch for ever; the refusal is a rule (the block's fault), and nothing
    /// is written. (The epoch's opening and the lazy settlement of an expired award are bookkeeping, not accepted items, and go through `apply`.)
    fn apply_live<R>(
        &mut self,
        city: u32,
        rule: impl FnOnce(&mut Treasury) -> Result<R, &'static str>,
    ) -> Result<R, CityError> {
        self.apply_checked(city, true, rule)
    }

    fn apply_checked<R>(
        &mut self,
        city: u32,
        live_only: bool,
        rule: impl FnOnce(&mut Treasury) -> Result<R, &'static str>,
    ) -> Result<R, CityError> {
        self.open_height.ok_or(CityError::NoOpenBlock)?;
        // One read of the row: a boundary repeats this for all 28,414 cities.
        let before = self.state(city)?;
        if live_only && before.removed_epoch.is_some() {
            return Err(CityError::Rule(
                "the city was removed by the Foundation's term decision: it takes no claim, sync, release, cancellation or fee",
            ));
        }
        let mut t = self.treasury_from(city, &before)?;
        let out = rule(&mut t).map_err(CityError::Rule)?;
        // The model knows nothing of a removal: the row's own flag is carried across.
        let after = CityState { removed_epoch: before.removed_epoch, ..CityState::from_treasury(&t) };
        self.put_state(city, before, after)?;
        Ok(out)
    }

    pub fn begin_block(&mut self, height: u64) -> Result<(), CityError> {
        if self.open_height.is_some() {
            return Err(CityError::BlockAlreadyOpen);
        }
        let expected = match self.tip_height {
            Some(tip) => tip.saturating_add(1),
            None => 0,
        };
        if height != expected {
            return Err(CityError::NonSequentialHeight { expected, got: height });
        }
        self.open_height = Some(height);
        self.pending.clear();
        self.touched.clear();
        self.credited.clear();
        Ok(())
    }

    /// **The cities the open block has credited so far, ascending** (a non-zero `credit` each): the block's "touch"
    /// set for lazy expiry (`mechanisms.md` §5 item 10).
    pub fn credited_cities(&self) -> Vec<u32> {
        self.credited.iter().copied().collect()
    }

    /// `demurrage_in[city] += owed` (FR6, FR19). **The only function that changes a counter's value upward, and nothing
    /// changes it downward** (`rollback_to` restores a before-image; it does not subtract). A zero credit writes
    /// nothing.
    ///
    /// This form credits a GENESIS city only (the epoch boundary's spill: seats are genesis cities, D-211); [`credit_at`](Self::credit_at) is the
    /// live-roster form every payment takes.
    pub fn credit(&mut self, city: u32, owed: u128) -> Result<(), CityError> {
        self.open_height.ok_or(CityError::NoOpenBlock)?;
        let len = self.roster_len();
        if city as usize >= len {
            return Err(CityError::CityNotInRoster { city, len });
        }
        self.credit_row(city, owed)
    }

    /// **Story 10.4: `credit` over the LIVE roster, at `epoch`**: a genesis city, or a city a complete decision added whose admission epoch has
    /// come. An id that is on no roster is `CityNotInRoster` and one admitted later is `CityNotYetAdmitted`, so a payment's demurrage never
    /// lands in a counter nobody could ever use, or before its city exists.
    pub fn credit_at(&mut self, city: u32, owed: u128, epoch: u32) -> Result<(), CityError> {
        self.open_height.ok_or(CityError::NoOpenBlock)?;
        self.member_at(city, epoch)?;
        self.credit_row(city, owed)
    }

    fn credit_row(&mut self, city: u32, owed: u128) -> Result<(), CityError> {
        if owed == 0 {
            return Ok(());
        }
        let before = self.row(city)?;
        let mut after = before;
        after.demurrage_in =
            phase1_math::add_demurrage(before.demurrage_in, owed).ok_or(CityError::CounterOverflow { city })?;
        self.put_state(city, before, after)?;
        self.credited.insert(city);
        Ok(())
    }

    /// §5.2a, D-51: the epoch-boundary snapshot, for **every** city on the roster, whether or not it ever claims. Called by
    /// the block that opens a new epoch, **before** that block's credits (and before any claim, release, expiry or
    /// cancellation of the epoch). Epochs strictly increase per city.
    pub fn open_epoch_all(&mut self, epoch: u32) -> Result<(), CityError> {
        self.open_height.ok_or(CityError::NoOpenBlock)?;
        for city in 0..self.roster_len() as u32 {
            self.apply(city, |t| t.open_epoch(epoch))?;
        }
        // Story 10.4: and every added city admitted by this epoch (a city is opened from its admission epoch, with the cap of an epoch in which
        // it accrues nothing yet). The list is the decisions' own, so no node can make it longer than a decision did (I-10).
        let admitted: Vec<u32> =
            self.term_tables()?.added().iter().filter(|a| a.boundary <= epoch).map(|a| a.city).collect();
        for city in admitted {
            self.apply(city, |t| t.open_epoch(epoch))?;
        }
        Ok(())
    }

    /// Opens one city's epoch (the unit `open_epoch_all` repeats).
    pub fn open_epoch(&mut self, city: u32, epoch: u32) -> Result<(), CityError> {
        self.apply(city, |t| t.open_epoch(epoch))
    }

    /// A worker claims an award: its **total** is encumbered, once, under the epoch's frozen cap. **Rejected, never
    /// clamped.** `award.encumbered` is set on success.
    pub fn claim(&mut self, city: u32, award: &mut Award, epoch: u32) -> Result<(), CityError> {
        let mut next = award.clone();
        self.apply_live(city, |t| t.claim(&mut next, epoch))?;
        *award = next;
        Ok(())
    }

    /// A checkpoint: pays the tranche out of the WIPF. `outflow` and `disencumbered_total` both rise by the tranche, so
    /// `available` is unchanged. **Uncapped** (D-45 item 6). Returns the tranche.
    pub fn release_tranche(&mut self, city: u32, award: &mut Award, bps: u16, epoch: u32) -> Result<u128, CityError> {
        self.release_tranche_minting(city, award, bps, epoch).map(|(due, _)| due)
    }

    /// `release_tranche`, also returning what consensus MINTS for it (Story 5.4, D-13, D-52): `(due, mint)`, where `mint` is
    /// `due` less the part the city's collected demurrage covers (drawn first). `minted` rises by `mint` in the same row
    /// write as `outflow`, so the attribution is published with the payout and anyone can re-add it. Atomic.
    pub fn release_tranche_minting(
        &mut self,
        city: u32,
        award: &mut Award,
        bps: u16,
        epoch: u32,
    ) -> Result<(u128, u128), CityError> {
        let mut next = award.clone();
        let out = self.apply_live(city, |t| t.release_tranche_minting(&mut next, bps, epoch))?;
        *award = next;
        Ok(out)
    }

    /// **Story 2.18 (D-128): an award's claim AND the fee of the item that carries it, as one atomic step.** The claim first
    /// (R-14 and §5.2a's cap), then `fee` through `phase1_math::Treasury::charge_fee` (R-14 again, and the same cumulative cap),
    /// on one copy of the row: on `Err` nothing is written and `award` is untouched. Returns the part of the fee consensus MINTS.
    pub fn claim_paying(&mut self, city: u32, award: &mut Award, fee: u128, epoch: u32) -> Result<u128, CityError> {
        let mut next = award.clone();
        let mint = self.apply_live(city, |t| {
            t.claim(&mut next, epoch)?;
            t.charge_fee(fee, epoch)
        })?;
        *award = next;
        Ok(mint)
    }

    /// **Story 9.1 (D-128): a stage release AND its fee, as one atomic step.** The tranche first (`release_tranche_minting`: not
    /// capped, D-45 item 6), then `fee` through `charge_fee_uncapped` (R-14 only: D-205, a release's fee is outside the epoch's cap). On `Err` nothing
    /// is written and `award` is untouched. Returns `((due, mint), fee_mint)`.
    pub fn release_paying(
        &mut self,
        city: u32,
        award: &mut Award,
        bps: u16,
        fee: u128,
        epoch: u32,
    ) -> Result<((u128, u128), u128), CityError> {
        let mut next = award.clone();
        let out = self.apply_live(city, |t| {
            let released = t.release_tranche_minting(&mut next, bps, epoch)?;
            // D-205 (Story 9.11, DW-525): a release's fee is NOT counted against the monthly cap; R-14 still bounds it.
            let fee_mint = t.charge_fee_uncapped(fee, epoch)?;
            Ok((released, fee_mint))
        })?;
        *award = next;
        Ok(out)
    }

    /// **Story 2.18 (D-128): a cancellation AND its fee, as one atomic step.** The remainder disencumbers first (so a fully
    /// encumbered city can still cancel and pay from what that frees, under R-14), then `fee` through `charge_fee_uncapped`
    /// (R-14 only). ⚠️ **D-829 (Story 17.14) amends D-128/D-205 (DW-344):** the fee is NOT counted against the epoch's cap, so a
    /// thief who has filled the cap cannot block the rightful holder's cancel (DR-4). Returns `(remainder, mint)`. On `Err`
    /// nothing is written.
    pub fn cancel_paying(&mut self, city: u32, award: &mut Award, fee: u128, epoch: u32) -> Result<(u128, u128), CityError> {
        let mut next = award.clone();
        let out = self.apply_live(city, |t| {
            let rem = t.cancel(&mut next)?;
            let mint = t.charge_fee_uncapped(fee, epoch)?;
            Ok((rem, mint))
        })?;
        *award = next;
        Ok(out)
    }

    /// **Story 2.18 (D-128): the fee of a stage action** that moves no award money of its own (a first sync). Story 9.1 wires it.
    /// `phase1_math::Treasury::charge_fee`, atomic. Returns the part consensus MINTS.
    pub fn charge_fee(&mut self, city: u32, fee: u128, epoch: u32) -> Result<u128, CityError> {
        self.apply_live(city, |t| t.charge_fee(fee, epoch))
    }

    /// **D-205 (Story 9.11, DW-525): the fee of a stage sync**, outside `MONTHLY_COMMITMENT_CAP` (R-14 still bounds it).
    pub fn charge_fee_uncapped(&mut self, city: u32, fee: u128, epoch: u32) -> Result<u128, CityError> {
        self.apply_live(city, |t| t.charge_fee_uncapped(fee, epoch))
    }

    /// **A scratch copy of these counters** for the judging pass (Story 2.18, D-127 §3.2): the same roster and tip, reading
    /// `counters` (a handle to the counter table as it stands) and writing only to memory. Drop it and nothing happened.
    pub(crate) fn scratch_over(&self, counters: Box<dyn KvStore>) -> CityCounters {
        CityCounters {
            roster_store: Box::new(crate::chain_storage::kv::MemKvStore::new()),
            counters: Box::new(crate::chain_storage::kv::OverlayKvStore::over(counters)),
            journal: Box::new(crate::chain_storage::kv::MemKvStore::new()),
            roster: self.roster.clone(),
            tip_height: self.tip_height,
            open_height: None,
            pending: Vec::new(),
            touched: HashSet::new(),
            credited: std::collections::BTreeSet::new(),
            // Story 10.3: the judging pass resolves entitlement exactly as the commit will (one decision store, one resolver).
            terms: self.terms.clone(),
        }
    }

    /// Six-month expiry: the unreleased remainder disencumbers; tranches already paid stay paid. Returns the remainder.
    /// Cap headroom already consumed this epoch is **not** refunded.
    pub fn expire(&mut self, city: u32, award: &mut Award, epoch: u32) -> Result<u128, CityError> {
        let mut next = award.clone();
        let rem = self.apply(city, |t| t.expire(&mut next, epoch))?;
        *award = next;
        Ok(rem)
    }

    /// **Story 16.24 (D-812 item 6): a VOID.** An award the old city key signed, still open when a re-key took effect: the remainder disencumbers exactly as
    /// an expiry's does (`Treasury::void`, the model's rule), released stages stand, nothing is burned. Whether the award is void is
    /// `phase1_math::rekey::voided`'s; the caller (the award store's prune) asks it first.
    pub fn void(&mut self, city: u32, award: &mut Award, epoch: u32) -> Result<u128, CityError> {
        let mut next = award.clone();
        let rem = self.apply(city, |t| t.void(&mut next, epoch))?;
        *award = next;
        Ok(rem)
    }

    /// Cancellation (Story 5.7 supplies the signature check): `encumbered - released` disencumbers.
    pub fn cancel(&mut self, city: u32, award: &mut Award) -> Result<u128, CityError> {
        let mut next = award.clone();
        let rem = self.apply_live(city, |t| t.cancel(&mut next))?;
        *award = next;
        Ok(rem)
    }

    /// **Story 2.19 (DW-175): the mint invariant on the live path, for the rows this block RAISED `minted` (or `outflow`) on and no
    /// others.** `mint::check_entitlement` walks the whole roster (28,414 rows); a block must not (I-10, DW-175's own warning). A city's
    /// `minted` rises only by a release's mint or an item fee's draw (D-128), and its `outflow` only by a release or a fee, so a release
    /// paid wholly from collected demurrage (no mint) is still checked against "no more charged to demurrage than collected". Every such
    /// write is in `pending` with its before-image, so the check costs the block's own item count, bounded by the D-130 limits. Each
    /// row's rule is the model's one statement (`Treasury::entitlement_violation`, NFR4). The full walk stays in the audit. `Ok` where
    /// neither rose.
    pub fn check_raised_mints_within_entitlement(&self, epoch_now: u32) -> Result<(), CityError> {
        self.open_height.ok_or(CityError::NoOpenBlock)?;
        for (city, before) in &self.pending {
            let after = self.row(*city)?;
            if after.minted > before.minted || after.outflow > before.outflow {
                let t = self.treasury_from(*city, &after)?;
                if let Some(rule) = t.entitlement_violation(epoch_now) {
                    return Err(CityError::Rule(rule));
                }
            }
        }
        Ok(())
    }

    pub fn commit_block(&mut self) -> Result<(), CityError> {
        let height = self.open_height.take().ok_or(CityError::NoOpenBlock)?;
        // Always a record, even an empty one: `rollback_to` reads every height it undoes.
        self.journal
            .put(&height_key(height), &encode_journal(&std::mem::take(&mut self.pending))?)?;
        self.journal.put(&META_TIP_HEIGHT, &height.to_be_bytes())?;
        self.tip_height = Some(height);
        Ok(())
    }

    /// **Story 6.4 (D-224): drops the journal record of the block at `height`**, which is below the rewind floor and so can never be undone
    /// again. The rows are untouched. The caller owns the rule that `height` is strictly below the floor; idempotent.
    pub(crate) fn evict_journal(&mut self, height: u64) -> Result<(), CityError> {
        self.journal.delete(&height_key(height))?;
        Ok(())
    }

    /// Undoes every block above `target_height`, newest first, by writing back the before-image its journal recorded (a
    /// counter that was zero before the block has its row removed, so the table is byte for byte what it was). Every
    /// record is read before anything is changed.
    pub fn rollback_to(&mut self, target_height: u64) -> Result<(), CityError> {
        if self.open_height.is_some() {
            return Err(CityError::BlockAlreadyOpen);
        }
        let tip = self.tip_height.ok_or(CityError::NoHistory)?;
        if target_height >= tip {
            return Err(CityError::CannotRollForward(target_height));
        }
        let mut records = Vec::new();
        for h in ((target_height + 1)..=tip).rev() {
            let bytes = self
                .journal
                .get(&height_key(h))?
                .ok_or(CityError::MissingJournalRecord(h))?;
            let before = decode_journal(&bytes)?;
            records.push((h, before));
        }
        for (h, before) in records {
            for (city, value) in before.into_iter().rev() {
                if value == CityState::default() {
                    self.counters.delete(&city_key(city))?;
                } else {
                    self.counters.put(&city_key(city), &value.encode())?;
                }
            }
            self.journal.delete(&height_key(h))?;
        }
        self.journal.put(&META_TIP_HEIGHT, &target_height.to_be_bytes())?;
        self.tip_height = Some(target_height);
        Ok(())
    }
}

/// Story 26.2 (D-919, D-925): the rules of this file that the genesis manifest carries, each read from the constant itself.
pub(crate) fn genesis_values() -> Vec<(&'static str, String)> {
    vec![
        ("GENESIS_ADMISSION_EPOCH", GENESIS_ADMISSION_EPOCH.to_string()),
    ]
}

#[cfg(test)]
mod tests;
