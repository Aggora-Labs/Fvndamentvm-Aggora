// Copyright 2026. The AggoraCoin Project
//
// Story 10.3 (D-208, D-211, D-214): **the node reads a city's entitlement across terms from the decision store, and does not re-implement the
// rule.** `docs/mechanisms.md` §3 is the rule; `phase1_math::entitlement` is the one resolver (NFR4); this file only turns the stored,
// sealed decision into the `TermSchedule` that function takes.
//
// * **The store is Story 10.2's** (`FoundationAccount`, the Foundation table: the seal rows, the chunk rows, the undo log). There is no second
//   table, nothing here writes, and nothing enters a committed root: an empty store changes no byte of any snapshot or root (D-214).
// * **A pure function of the store, no "apply" step, no sweep** (I11, D-129). A city's schedule is resolved on its first touch from the
//   decisions the store holds: for each stored boundary, the latest seal's table, if and only if every chunk landed (`term_decision_stamp`).
//   Nothing walks 28,414 cities. (A loop over the roster resolves the tables ONCE with `tables` and asks `schedule_in` per city.) A decision for boundary `B` changes no epoch before `B` (`entitlement` ignores a term that has not begun),
//   so resolving one the Foundation may still replace (before its cutoff) can change nothing the chain has already used.
// * **A rewind only rewinds the store** (I12). The cache below is keyed by the decision's identity (revision, Merkle root, chunk count), re-read
//   on every `tables` call (one seek per stored boundary plus two row reads each; the cache saves only the re-judging and re-decoding of a decision's chunks), so a seal that is replaced or rewound away misses the cache and a rebuilt table takes its place. A boundary no longer
//   sealed is dropped.
// * **Fallback is structural** (I14): a boundary with no complete decision contributes no entry, so its term accrues at the genesis rate.
//   There is no "revert" to run, and a decision lasts one term because `TermSchedule` entries apply to their own term only.
// * **Additions (Story 10.4) are read the same way.** A decision's `add` entries are the ADDED CITIES: city `28,414 + k` is the `k`-th addition
//   of the complete decisions, boundary by boundary. There is no second table and no apply step: the live roster is the genesis roster plus
//   `Tables::added`, a pure function of the decision store, so a rewind that undoes a decision undoes its cities (`mechanisms.md` §3 item 7).
//   A city is admitted AT its decision's boundary (`admission_epoch` = boundary: it accrues zero in that epoch) and takes the decided zone,
//   amount and key; in a term with no decision it accrues ZERO (D-215 item 2, `TermSchedule::added`).
// * **Removals (Story 10.5) are read from here and applied elsewhere.** `Tables::removals_at` hands back a complete decision's removal list
//   (city, code, public reason) and `CityCounters::apply_removals` turns it into a permanent flag on a city's row at the end of the epoch
//   before the boundary, for the cities with no encumbrance (the rest are SKIPPED). The flag lives in the city row, so a rewind restores it with
//   the row (the counters' journal) and nothing here writes. `TermResolver::named_for_removal` is the new-award FREEZE: a city the LATEST seal
//   for the next boundary names cannot register an award (a replacement seal lifts it, I23).
// * ⛔ The decision is re-judged whole (`verify_complete`) the first time it is read, before any city uses it; a stored decision that fails is
//   a corrupt store and an error, never a silent fallback.
use std::{cell::RefCell, collections::BTreeMap, sync::Arc};

use phase1_math::TermSchedule;


use crate::chain_storage::{
    city_counters::{CityError, Roster},
    foundation::{
        term::{AddedCity, TermDecisionStamp, TermEntry, TermRemoval},
        FoundationAccount,
    },
};

/// One boundary's sparse table: city id to its annual amount for the term that begins at the boundary (a rate entry's, or an addition's).
type RateTable = Arc<BTreeMap<u32, u64>>;
type Additions = Arc<Vec<AddedCity>>;
type Removals = Arc<Vec<TermRemoval>>;

/// Every complete decision, ascending by boundary, and every city they added: what a roster loop resolves once.
#[derive(Debug, Clone, Default)]
pub struct Tables {
    terms: Vec<(u32, RateTable)>,
    /// Every added city of every complete decision, ascending by id (boundaries ascend, ids are sequential): city `CITY_COUNT + k` is `added[k]`.
    added: Vec<AddedCity>,
    /// Story 10.5: every complete decision's removals (the public reasons included), ascending by boundary.
    removals: Vec<(u32, Removals)>,
}

impl Tables {
    /// The tables of a store with no decision: the genesis schedule and no added city.
    pub fn none() -> Self {
        Self::default()
    }

    /// Every added city, ascending by id (`CITY_COUNT + k` is the `k`-th).
    pub fn added(&self) -> &[AddedCity] {
        &self.added
    }

    /// **Story 10.5: the removals of the COMPLETE decision for `boundary`** (city, reason code, public reason text), ascending by city: `None` where
    /// the boundary has no complete decision (the genesis schedule applies and nothing is removed).
    pub fn removals_at(&self, boundary: u32) -> Option<&[TermRemoval]> {
        self.removals.iter().find(|(b, _)| *b == boundary).map(|(_, r)| r.as_slice())
    }

    /// **Story 10.6: every complete decision's removal list**, ascending by boundary (a read; the lists are the seals' own, each bounded by
    /// `TERM_SEAL_MAX_BYTES`).
    pub fn removal_lists(&self) -> impl Iterator<Item = (u32, &[TermRemoval])> {
        self.removals.iter().map(|(b, r)| (*b, r.as_slice()))
    }

    /// The city a complete decision added under this id, whether or not its admission epoch has come.
    pub fn added_city(&self, city: u32) -> Option<&AddedCity> {
        let k = (city as usize).checked_sub(phase1_math::CITY_COUNT)?;
        self.added.get(k).filter(|a| a.city == city)
    }

    /// The live roster's length once every complete decision is in: the genesis roster plus the added cities.
    pub fn live_len(&self) -> usize {
        phase1_math::CITY_COUNT + self.added.len()
    }
}

pub struct TermResolver {
    source: FoundationAccount,
    cache: RefCell<BTreeMap<u32, (TermDecisionStamp, RateTable, Additions, Removals)>>,
}

impl TermResolver {
    /// `source` is a view of the Foundation table; only its term reads are used (never its balance).
    pub fn new(source: FoundationAccount) -> Self {
        Self { source, cache: RefCell::new(BTreeMap::new()) }
    }

    /// The tables of every boundary that has a complete decision, ascending by boundary. A loop over many cities calls this once.
    /// `Err` if a stored boundary is 0 or not a multiple of `DECISION_TERM_EPOCHS` (a corrupt store).
    pub fn tables(&self, roster: &Roster) -> Result<Tables, CityError> {
        let terms_err = |e: crate::chain_storage::foundation::FoundationStoreError| CityError::Terms(e.to_string());
        let sealed = self.source.term_sealed_boundaries().map_err(terms_err)?;
        let mut cache = self.cache.borrow_mut();
        cache.retain(|b, _| sealed.contains(b));
        let mut out = Tables::none();
        for boundary in sealed {
            if boundary == 0 || boundary % phase1_math::DECISION_TERM_EPOCHS != 0 {
                return Err(CityError::Terms(format!("a stored seal names boundary {boundary}, not a positive multiple of the term length")));
            }
            let Some(stamp) = self.source.term_decision_stamp(boundary).map_err(terms_err)? else {
                cache.remove(&boundary);
                continue;
            };
            if let Some((cached, table, added, removals)) = cache.get(&boundary) {
                if *cached == stamp {
                    out.terms.push((boundary, table.clone()));
                    out.added.extend(added.iter().copied());
                    out.removals.push((boundary, removals.clone()));
                    continue;
                }
            }
            let decision = self
                .source
                .decision_for(boundary)
                .map_err(terms_err)?
                .ok_or_else(|| CityError::Terms(format!("boundary {boundary}: a complete stamp but no decision")))?;
            // Story 1.24: each roster city's own frozen genesis amount (it was its zone's).
            let rate_of = |c: u32| roster.get(c).map(|r| r.genesis_rate());
            // Judged against the cities the EARLIER decisions added (read from the store) and the keys no addition may take.
            self.source
                .term_verify_complete(&decision.seal, &decision.chunks, &rate_of)
                .map_err(|e| CityError::Terms(e.to_string()))?;
            let mut table = BTreeMap::new();
            for chunk in &decision.chunks {
                for e in &chunk.entries {
                    // A rate entry's amount, or an addition's: both are what the city accrues a year in this term. Removals are not entries:
                    // they are the seal's own list (below), applied as a flag on the city's row.
                    match e {
                        TermEntry::Rate { city, amount } | TermEntry::Add { city, amount, .. } => {
                            table.insert(*city, *amount);
                        },
                    }
                }
            }
            let table: RateTable = Arc::new(table);
            let added: Additions = Arc::new(decision.additions());
            let removals: Removals = Arc::new(decision.seal.removals.clone());
            cache.insert(boundary, (stamp, table.clone(), added.clone(), removals.clone()));
            out.terms.push((boundary, table));
            out.added.extend(added.iter().copied());
            out.removals.push((boundary, removals));
        }
        Ok(out)
    }

    /// **Story 10.4: the key the decision that added `city` gave it**: `Ok(None)` for an id nobody added, `Err` if the store or the roster cannot be
    /// read. ⛔ An unreadable store is never "no key": the caller must not turn it into a bad signature (a machine's fault, not the block's).
    pub fn added_key(&self, city: u32) -> Result<Option<phase1_math::CityPublicKey>, CityError> {
        let roster = Roster::frozen()?;
        Ok(self.tables(&roster)?.added_city(city).map(|a| a.key))
    }

    /// **Story 10.5 (I18): is `city` named for removal by the LATEST seal for the next boundary after `epoch`?** The seal alone, not the whole
    /// decision: the freeze begins at the seal's block, before its chunks have landed. A replacement seal that no longer names the city lifts it
    /// (I23), and a boundary already reached has nothing to freeze: the removal was applied or skipped. One seek and one row read.
    pub fn named_for_removal(&self, city: u32, epoch: u32) -> Result<bool, CityError> {
        let next = (u64::from(phase1_math::term_of(epoch)) + 1) * u64::from(phase1_math::DECISION_TERM_EPOCHS);
        let Ok(next) = u32::try_from(next) else { return Ok(false) };
        let seal = self.source.term_seal(next).map_err(|e| CityError::Terms(e.to_string()))?;
        Ok(seal.is_some_and(|s| s.seal.removals.binary_search_by_key(&city, |r| r.city).is_ok()))
    }

    /// **Story 16.24 (D-812): the key record of `city`**, `None` for a city never re-keyed: one row read of the Foundation table, the SAME read the key
    /// table, the award store and the counters all make (`CityKeys::key_at`, `CityCounters::key_status`), so they can never disagree. ⛔ An unreadable
    /// store is `Err`, never "no record": the caller must not turn it into a bad signature (a machine's fault, not the block's).
    pub fn key_record(&self, city: u32) -> Result<Option<phase1_math::rekey::CityKeyRecord>, CityError> {
        self.source
            .rekey_record(city)
            .map(|r| r.map(|s| s.record))
            .map_err(|e| CityError::Terms(e.to_string()))
    }

    /// `city`'s schedule across terms under already-resolved `tables`: sparse, one entry per decided term that names it. An ADDED city's
    /// schedule is `TermSchedule::added`: a term with no entry accrues zero (D-215 item 2).
    pub fn schedule_in(tables: &Tables, city: u32) -> Result<TermSchedule, CityError> {
        let mut entries = Vec::new();
        for (boundary, table) in &tables.terms {
            if let Some(amount) = table.get(&city) {
                entries.push((boundary / phase1_math::DECISION_TERM_EPOCHS, u128::from(*amount)));
            }
        }
        if tables.added_city(city).is_some() {
            TermSchedule::added(entries).map_err(CityError::Rule)
        } else {
            TermSchedule::new(entries).map_err(CityError::Rule)
        }
    }
}
