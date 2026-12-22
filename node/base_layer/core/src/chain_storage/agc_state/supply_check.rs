// Copyright 2026. The AggoraCoin Project
//
// Story 18.15 (D-828, Deep Reassessment §6.3 item 7, D-827 R12): **the supply audit as an alarm.** With the `supply-check` Cargo feature a node
// recomputes, at the end of every block apply and BEFORE the block's record is written, what the block puts into the supply, and compares it with
// what the state is about to record. A difference is a NODE STOP with a named error ([`AgcStateError::SupplyDifference`]): the block is not kept
// (its batch is never committed), it is NOT put on the bad-block list (the block may be honest and the state wrong), and the node's fatal signal fires.
//
// ⛔ **The arithmetic is Story 18.14's ONE fold** (`audit::PoolFold`, `audit::re_add`): there is no second implementation here.
// ⛔ **It only reads.** No validity rule, constant, wire format or key changes; with the feature off none of this is compiled.
//
// What is checked, and the honest limits:
//  * **reward**: `block_reward(parent.generated_after)`, always (it needs the parent's record alone).
//  * **city counter**: each city's counter rose by exactly `re_add` of the block's `(city, owed)` tuples, always.
//  * **coinbase amount** and **public-note total** (releases and Foundation notes) and the pool total: from a HELD `PoolFold`, which exists only while
//    the node has applied every block since height 1 in one run. A fold cannot un-step, so a rewind, a reload or a restart DROPS it (reorg-safe, never
//    stale), and a node that did not start at height 0 never has one. Without it the check still covers the reward, the counters and the sum of the
//    Foundation's notes (the last notes of the record), and says so at debug level. A restart therefore weakens the check; a sync from genesis in
//    one run, which is what a test and a young chain do, has all of it.
//  * **not checked**: a release's tranche and an award row's progress come from the state's own award table, which the check cannot re-derive from
//    the block alone (only the fold's own re-derivation of a release's `due` is compared, when the fold is held). A forged award row is invisible.

use tari_common::configuration::Network;

use super::AgcStateError;

/// The refusal of a build that carries the feature on a network that does not honour it. Without the feature it is always `Ok`. The node calls it
/// at start-up, before a directory is made or a database opens (`agc_selector::check_start_network`).
pub fn check_feature_network(network: Network) -> Result<(), AgcStateError> {
    #[cfg(feature = "supply-check")]
    if !matches!(network, Network::LocalNet | Network::TestNet) {
        return Err(AgcStateError::SupplyCheckOffNetwork(format!("{network:?}")));
    }
    #[cfg(not(feature = "supply-check"))]
    let _ = network;
    Ok(())
}

#[cfg(feature = "supply-check")]
pub(super) use enabled::SupplyCheck;
#[cfg(all(test, feature = "supply-check"))]
pub(super) use enabled::{counter_difference, fall_difference};

#[cfg(feature = "supply-check")]
mod enabled {
    use super::super::{
        audit::{fold_for_network, re_add, PoolFold},
        AgcChainState, AgcStateError, ChainRecord, PaymentCheck,
    };
    use crate::blocks::agc_block::{AgcBlock, AgcBlockBody};
    use crate::chain_storage::chain_model_driver::FATAL_EXIT_CODE_POISONED;

    /// A figure that only rises (a city counter, the generated total) and FELL: reported by its absolute values, `re_derived` the value it had to be at
    /// least (the before-value) and `recorded` the value it has, never read as a rise of 0.
    pub(in super::super) fn fall_difference(height: u64, quantity: &'static str, was: u128, now: u128) -> Option<AgcStateError> {
        (now < was).then_some(AgcStateError::SupplyDifference { height, quantity, city: None, re_derived: was, recorded: now })
    }

    /// One city's counter against what `re_add` says it rose by. A FALL is a difference too: `re_derived` is then the value it had to reach
    /// (`was + want`) and `recorded` the value it holds (absolute figures, so they can never print equal).
    pub(in super::super) fn counter_difference(height: u64, city: u32, was: u128, now: u128, want: u128) -> Option<AgcStateError> {
        if now < was {
            return Some(AgcStateError::SupplyDifference {
                height,
                quantity: "city counter",
                city: Some(city),
                re_derived: was.saturating_add(want),
                recorded: now,
            });
        }
        let rose = now - was;
        (rose != want).then_some(AgcStateError::SupplyDifference { height, quantity: "city counter", city: Some(city), re_derived: want, recorded: rose })
    }

    /// The held fold (see the module comment). `None` is "not available now", never "wrong".
    #[derive(Default)]
    pub(in super::super) struct SupplyCheck {
        fold: Option<PoolFold>,
    }

    impl SupplyCheck {
        /// Drops the fold: a rewind, a reload or a failed check leaves it unable to describe the tip.
        pub(in super::super) fn forget(&mut self) {
            self.fold = None;
        }

        /// Whether a fold is held now (tests).
        #[cfg(test)]
        pub(in super::super) fn fold_is_held(&self) -> bool {
            self.fold.is_some()
        }
    }

    impl<V: PaymentCheck> AgcChainState<V> {
        /// The counters of the cities this body credits, read before its credits are staged.
        pub(in super::super) fn supply_counters_before(&self, body: &AgcBlockBody) -> Result<Vec<(u32, u128)>, AgcStateError> {
            let mut cities: Vec<u32> = body.payment_credits().map(|(c, _)| c).collect();
            cities.sort_unstable();
            cities.dedup();
            cities.into_iter().map(|c| Ok((c, self.cities.demurrage_in(c)?))).collect()
        }

        /// Each credited city's counter rose by exactly what `re_add` of this block says.
        pub(in super::super) fn supply_check_counters(&self, block: &AgcBlock, before: &[(u32, u128)]) -> Result<(), AgcStateError> {
            let height = block.header.height;
            let expected = re_add([block])?;
            for (city, was) in before {
                let now = self.cities.demurrage_in(*city)?;
                let want = expected.get(city).copied().unwrap_or(0);
                if let Some(e) = counter_difference(height, *city, *was, now, want) {
                    return Err(e);
                }
            }
            Ok(())
        }

        /// The block's reward, coinbase amount and public notes against the record about to be written.
        pub(in super::super) fn supply_check_record(
            &mut self,
            block: &AgcBlock,
            prev: &ChainRecord,
            record: &ChainRecord,
        ) -> Result<(), AgcStateError> {
            let height = block.header.height;
            let differ = |quantity: &'static str, re_derived: u128, recorded: u128| {
                AgcStateError::SupplyDifference { height, quantity, city: None, re_derived, recorded }
            };
            // A running total that FELL is a difference of its own, never a reward of 0 (see `fall_difference`).
            if let Some(e) = fall_difference(height, "generated total", prev.generated_after, record.generated_after) {
                return Err(e);
            }
            let recorded_reward = record.generated_after - prev.generated_after;
            let recorded_coinbase = record.coinbase.as_ref().map_or(0, |c| u128::from(c.amount));
            let recorded_notes = record
                .public_notes
                .iter()
                .try_fold(0u128, |a, n| a.checked_add(u128::from(n.opening.amount)))
                .unwrap_or(u128::MAX);

            // The held fold, if it is still this chain's: the next height, and what it minted is what the parent records.
            let usable = self.supply.fold.as_ref().is_some_and(|f| f.next_height() == height && f.generated() == prev.generated_after);
            if !usable {
                self.supply.fold = (height == 1).then(|| fold_for_network(self.network));
            }
            let stepped = match self.supply.fold.as_mut() {
                Some(fold) => match fold.step_facts(block) {
                    Ok((totals, inflow, _)) => Some((totals, inflow)),
                    Err(e) => {
                        // The fold refused a block this node accepted: said loudly, and the fold dropped (not a stop: a refusal is not a number).
                        log::error!(target: "agc::supply_check", "the supply fold refused block {height}, which this node accepted: {e}");
                        self.supply.fold = None;
                        None
                    },
                },
                None => None,
            };
            match stepped {
                Some((totals, inflow)) => {
                    if recorded_reward != inflow.reward {
                        return Err(differ("reward", inflow.reward, recorded_reward));
                    }
                    if record.generated_after != totals.generated {
                        return Err(differ("generated total", totals.generated, record.generated_after));
                    }
                    if recorded_coinbase != inflow.coinbase {
                        return Err(differ("coinbase", inflow.coinbase, recorded_coinbase));
                    }
                    if recorded_notes != inflow.public_notes {
                        return Err(differ("public notes", inflow.public_notes, recorded_notes));
                    }
                    log::debug!(target: "agc::supply_check", "block {height}: supply check passed in full (pool {})", totals.pool);
                },
                None => {
                    let reward = phase1_math::block_reward(prev.generated_after);
                    if recorded_reward != reward {
                        return Err(differ("reward", reward, recorded_reward));
                    }
                    // The Foundation's notes are the record's last public notes, one per payment; their sum is the payments' amounts.
                    let n = block.body.foundation_payments.len();
                    let want: u128 = block.body.foundation_payments.iter().map(|p| u128::from(p.amount)).sum();
                    let tail = record.public_notes.len().checked_sub(n).map(|from| &record.public_notes[from..]);
                    let got: u128 = tail.map_or(u128::MAX, |t| t.iter().map(|x| u128::from(x.opening.amount)).sum());
                    if got != want {
                        return Err(differ("public notes", want, got));
                    }
                    log::debug!(target: "agc::supply_check", "block {height}: supply check passed (partial: no held fold)");
                },
            }
            Ok(())
        }

        /// A difference stops the node: the fold is dropped, the error is logged and the node's fatal signal fires (the same exit code as a poisoned
        /// state, so a supervisor does not restart-loop it). NOT durable and NOT a poison: the block was never committed, so a restart finds the parent
        /// as the tip and checks the same block again. The error is returned for the caller to route through `recover`.
        pub(in super::super) fn supply_stop(&mut self, e: AgcStateError) -> AgcStateError {
            self.supply.forget();
            log::error!(target: "agc::supply_check", "THE SUPPLY CHECK STOPS THIS NODE: {e}");
            if let Some(fatal) = &self.fatal {
                fatal.fire_with_code(format!("the supply check found a difference: {e}"), FATAL_EXIT_CODE_POISONED);
            }
            e
        }
    }
}
