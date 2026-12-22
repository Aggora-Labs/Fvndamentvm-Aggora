// Copyright 2026. The AggoraCoin Project
//
// Story 5.4: **mint at payout** (`design.md` §5.5; `mechanisms.md` §3; D-13, D-14, D-52, D-69, D-76).
//
// A zone deposit is an ENTITLEMENT, and a city holds no coins. Coins are created only when a city pays out, and only the part
// of the payout its collected demurrage does not cover. The rule is `phase1_math::mint_at_payout` (NFR4: one copy); the
// counter it reads and writes, `minted`, lives in the city's row beside `outflow` and moves in the same write, so the
// attribution is published like every other counter move and anyone can re-add it.
//
// * ⛔ **D-52, the draw order: collected demurrage first, the zone-deposit entitlement the remainder.** An ATTRIBUTION rule for
//   supply accounting, not a liquidity rule. `outflow - minted` is the demurrage drawn so far; `minted` is the entitlement drawn.
// * ⛔ **A city mint is NOT in `already_generated_coins`** (D-69, D-76). Nothing in this module takes, returns or touches the
//   block-reward accumulator, and a test scans this file to hold it to that. Three issuance streams: the block reward (the only
//   one in that field), city mints, and the Foundation's 3M a year.
// * **The global invariant** (`check_entitlement`): for every city on the roster, `minted <= entitlement(genesis_rate, schedule,
//   epoch, admission_epoch)` (D-14, rounded once; Story 10.3: across terms, `deposit_in` where no decision is stored), and `outflow - minted <= demurrage_in`. It holds by construction (R-14 bounds
//   `outflow` by `deposit + demurrage`); this walks every city so a corrupt or hand-edited store cannot pass quietly.
//   The genesis rate (the city's own frozen `agc_per_year`, Story 1.24) and admission epoch are read from the frozen roster row and never
//   recomputed (D-16).
use crate::chain_storage::city_counters::{CityCounters, CityError};

/// One release's attribution, as it is published: how much of `due` the city's collected demurrage covered, and how much
/// consensus minted. `from_demurrage + minted == due`, exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attribution {
    pub due: u128,
    pub from_demurrage: u128,
    pub minted: u128,
}

impl Attribution {
    /// The attribution of a release of `due` that minted `minted`. `None` where `minted > due` (not a state the rule reaches).
    pub fn new(due: u128, minted: u128) -> Option<Self> {
        Some(Attribution { due, from_demurrage: due.checked_sub(minted)?, minted })
    }
}

/// A city that broke the invariant, and how: `rule` is the clause `phase1_math::Treasury::entitlement_violation` names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Violation {
    pub city: u32,
    pub rule: &'static str,
    pub minted: u128,
    pub outflow: u128,
    pub demurrage_in: u128,
}

/// Total coins ever minted through cities (the sum of every `minted` counter). Overflow of `u128` is an error, as in
/// `total_accrued`.
pub fn total_minted(cities: &CityCounters) -> Result<u128, CityError> {
    cities.roster().ok_or(CityError::RosterMissing)?;
    let mut total: u128 = 0;
    // Story 10.4: the LIVE roster (genesis plus every added city).
    for city in 0..roster_len_u32(cities.live_len()?)? {
        total = total
            .checked_add(cities.state(city)?.minted)
            .ok_or(CityError::Rule("total minted passes 2^128"))?;
    }
    Ok(total)
}

/// Total entitlement accrued across the roster at `epoch_now` (D-14, rounded once per city).
pub fn total_accrued(cities: &CityCounters, epoch_now: u32) -> Result<u128, CityError> {
    let roster = cities.roster().ok_or(CityError::RosterMissing)?;
    // Story 10.3: the decisions are resolved ONCE, not per city (28,414 times).
    let tables = cities.term_tables()?;
    let mut total: u128 = 0;
    for city in 0..roster_len_u32(roster.len() + tables.added().len())? {
        let r = cities.record_with(city, &tables)?;
        // Story 10.5: a removed city's entitlement stops at its removal epoch (the row's flag), so the audit's total agrees with the counters.
        let schedule = cities.schedule_for(&tables, city, &cities.state(city)?)?;
        let d = phase1_math::entitlement(r.genesis_rate(), &schedule, epoch_now, r.admission_epoch).map_err(CityError::Rule)?;
        total = total.checked_add(d).ok_or(CityError::Rule("total accrued entitlement passes 2^128"))?;
    }
    Ok(total)
}

fn roster_len_u32(len: usize) -> Result<u32, CityError> {
    u32::try_from(len).map_err(|_| CityError::Rule("the roster is longer than a u32 city id"))
}

/// **The node-level invariant.** `Ok(None)` when every city holds it at `epoch_now`; `Ok(Some(v))` names the first that does not.
/// The per-city rule is `phase1_math::Treasury::entitlement_violation` (NFR4: one copy), over the city's row and its frozen
/// roster record: `minted <= entitlement(genesis_rate, schedule, epoch_now, admission_epoch)`, `minted <= outflow`, and `outflow - minted <=
/// demurrage_in`. Summed, that gives `total_minted <= total_accrued`.
pub fn check_entitlement(cities: &CityCounters, epoch_now: u32) -> Result<Option<Violation>, CityError> {
    let roster = cities.roster().ok_or(CityError::RosterMissing)?;
    let tables = cities.term_tables()?;
    for city in 0..roster_len_u32(roster.len() + tables.added().len())? {
        let s = cities.state(city)?;
        if let Some(rule) = cities.treasury_with(city, &s, &tables)?.entitlement_violation(epoch_now) {
            return Ok(Some(Violation {
                city,
                rule,
                minted: s.minted,
                outflow: s.outflow,
                demurrage_in: s.demurrage_in,
            }));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests;
