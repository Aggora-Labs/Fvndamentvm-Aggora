// Copyright 2026. The AggoraCoin Project
//
// **The city mint rules, from blocks alone.** A city's new coins depend on what it collected, what it was awarded and paid out, the
// fees of its items and the Foundation's term decisions. All of that is in the blocks or compiled into the node, so this runs the
// node's own city engines over an empty store in memory, block by block, in the order of `stage_and_commit`. No rule is written
// here: an item the engines refuse, or a city whose row breaks the mint invariant, stops the audit. Offline, and it reads no
// node's database.
use tari_common::configuration::Network;
use tari_transaction_components::consensus::ConsensusConstants;

use super::{
    super::{city_standing_of, genesis_rate_of, stage_boundary_if_due, stage_epoch_boundary, stage_removals, touched_cities, Engines},
    not_the_chain,
    AuditError,
};
use crate::{
    blocks::agc_block::{item_fee, AgcBlock, StageAction},
    chain_storage::{
        atomic::{MemAtomicStore, StagedChain},
        city_counters::CityCounters,
        poseidon2::Poseidon2,
    },
};

/// The node's engines, and the store they stage into. Only the city, award, key and Foundation engines are driven.
pub(in super::super) struct CityReplay {
    staged: StagedChain,
    hasher: Poseidon2,
    pub(in super::super) engines: Engines,
    blocks_per_epoch: u64,
}

/// An engine's own failure at `height`, where no one city can be named.
fn failed(height: u64, why: impl std::fmt::Display) -> AuditError {
    not_the_chain(format!("block {height}: the node's city rules refuse it: {why}"))
}

impl CityReplay {
    /// The state after height 0, as `apply_genesis` writes it.
    pub(super) fn at_genesis(network: Network) -> Result<CityReplay, AuditError> {
        let staged = StagedChain::new(Box::new(MemAtomicStore::new()));
        let mut hasher = Poseidon2::new().map_err(|e| failed(0, e))?;
        let blocks_per_epoch = ConsensusConstants::agc_blocks_per_epoch(network);
        let mut engines = Engines::open(&staged, &mut hasher, blocks_per_epoch, network, None)?;
        engines.cities.write_genesis_roster().map_err(|e| failed(0, e))?;
        engines.city_keys.write_genesis_keys().map_err(|e| failed(0, e))?;
        engines.foundation.write_genesis().map_err(|e| failed(0, e))?;
        engines.cities.begin_block(0).map_err(|e| failed(0, e))?;
        stage_epoch_boundary(&mut engines.foundation, &mut engines.cities, 0)?;
        engines.cities.commit_block().map_err(|e| failed(0, e))?;
        engines.awards.begin_block(0).map_err(|e| failed(0, e))?;
        engines.awards.commit_block().map_err(|e| failed(0, e))?;
        staged.commit().map_err(|e| failed(0, e))?;
        Ok(CityReplay { staged, hasher, engines, blocks_per_epoch })
    }

    /// The city part of the block's apply, then the mint invariant on every city the block touched. After an `Err` the replay is spent.
    pub(super) fn step(&mut self, block: &AgcBlock) -> Result<(), AuditError> {
        let height = block.header.height;
        let epoch = phase1_math::epoch_at_height_in(height, self.blocks_per_epoch);
        let Engines { cities, city_keys, awards, foundation, .. } = &mut self.engines;
        cities.begin_block(height).map_err(|e| failed(height, e))?;
        if epoch != phase1_math::epoch_at_height_in(height.saturating_sub(1), self.blocks_per_epoch) {
            cities.open_epoch_all(epoch).map_err(|e| failed(height, e))?;
        }
        stage_boundary_if_due(foundation, cities, height)?;
        for (city, owed) in block.body.payment_credits() {
            cities.credit_at(city, u128::from(owed), epoch).map_err(|e| failed(height, e))?;
        }
        awards.begin_block(height).map_err(|e| failed(height, e))?;
        let touched = touched_cities(awards, &mut self.hasher, cities.credited_cities(), &block.body)?;
        awards.prune_and_drop(cities, &touched, epoch, |_, _| Ok(())).map_err(|e| failed(height, e))?;

        for award in &block.body.awards {
            if let Err(e) = awards.register_paying(award, city_keys, cities, epoch, item_fee(award)) {
                return Err(refused(cities, height, epoch, award.terms.city, e));
            }
        }
        for action in &block.body.stage_actions {
            let fee = item_fee(action);
            let city = match action {
                StageAction::Sync { c, k1_public, .. } => awards.sync_city(c, k1_public, &mut self.hasher),
                StageAction::Release { c, .. } => awards.release_city(c),
            }
            .map_err(|e| failed(height, e))?
            .ok_or_else(|| failed(height, "a stage action names no live award"))?;
            let done = match action {
                StageAction::Sync { c, k1_public, payee, signature } => awards
                    .sync_paying(c, k1_public, *payee, signature, epoch, &mut self.hasher, cities, fee)
                    .map(|_| ()),
                StageAction::Release { c, k_i, bps } => {
                    awards.release_paying(c, k_i, *bps, cities, epoch, &mut self.hasher, fee).map(|_| ())
                },
            };
            if let Err(e) = done {
                return Err(refused(cities, height, epoch, city, e));
            }
        }
        for cancel in &block.body.cancels {
            if let Err(e) = awards.cancel_paying(cancel, city_keys, cities, epoch, item_fee(cancel)) {
                return Err(refused(cities, height, epoch, cancel.terms.city, e));
            }
        }
        foundation.apply_payments(height, &block.body.foundation_payments).map_err(|e| failed(height, e))?;
        {
            let rate = genesis_rate_of(cities);
            let standing_of = city_standing_of(cities);
            foundation.apply_term_items_with(height, &block.body.term_items, &rate, &standing_of).map_err(|e| failed(height, e))?;
        }
        stage_removals(cities, awards, self.blocks_per_epoch, height, epoch)?;
        for &city in &touched {
            if let Some((minted, entitled, Some(why))) = standing(cities, city, epoch) {
                return Err(AuditError::CityMint { height, city, minted, entitled, why: why.into() });
            }
        }
        awards.commit_block().map_err(|e| failed(height, e))?;
        cities.commit_block().map_err(|e| failed(height, e))?;
        // Nothing here is ever rewound.
        cities.evict_journal(height).map_err(|e| failed(height, e))?;
        self.staged.commit().map_err(|e| failed(height, e))?;
        Ok(())
    }
}

/// An item the engines refused: names the city, what it had minted and what it was entitled to. A city on no roster has neither.
fn refused(cities: &CityCounters, height: u64, epoch: u32, city: u32, why: impl std::fmt::Display) -> AuditError {
    match standing(cities, city, epoch) {
        Some((minted, entitled, _)) => AuditError::CityMint { height, city, minted, entitled, why: why.to_string() },
        None => failed(height, why),
    }
}

/// What `city` has minted, what it is entitled to at `epoch`, and the clause of the node's mint invariant it breaks, if it does.
fn standing(cities: &CityCounters, city: u32, epoch: u32) -> Option<(u128, u128, Option<&'static str>)> {
    let row = cities.state(city).ok()?;
    let treasury = cities.treasury_from(city, &row).ok()?;
    let entitled = phase1_math::entitlement(treasury.genesis_rate, &treasury.schedule, epoch, treasury.admission_epoch).ok()?;
    Some((row.minted, entitled, treasury.entitlement_violation(epoch)))
}
