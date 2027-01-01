// Copyright 2026. The AggoraCoin Project
//
// Story 2.6c, DW-124 (D-63 §1): **a reorg cannot run without fork choice, and fork choice is the consensus comparer's.**
//
// Fork choice is not new work. It is already consensus, inherited with the Tari fork: `ChainStrengthComparer`
// (`consensus/chain_strength_comparer.rs`) is what `swap_to_highest_pow_chain` asks, and it requires the replacing chain to
// compare *strictly greater* than the one it replaces. What was missing is that `AgcChainState::reorg` took no work argument
// while its own doc asserted "the node followed a heavier branch": a precondition it had no parameter to check.
//
// So `reorg` now takes a [`ForkChoice`], and there is **one** way to hold one: [`AgcChainState::choose_fork`], which authenticates
// the branch's headers, sums the work of both branches and asks the consensus manager's comparer. The fields are private to
// this module and the only constructor is `decide`, which takes the comparer as an argument and refuses unless the answer is
// `Ordering::Greater`. It is not a `bool`, and `agc_state` does not know what "heavier" means: NFR4, one copy of consensus
// arithmetic. ⛔ **This adds no consensus rejection**: it refuses exactly what `swap_to_highest_pow_chain` already refuses
// (a branch that is equal or weaker), one layer lower, in a place a caller cannot bypass (D-63 §1).
//
// **What is compared.** The work *above the fork point* of each side: the sum of the targets the blocks' proofs of work were
// measured against (`ChainRecord::target_difficulty` for the chain being replaced, `HeaderFacts::target` for the branch, which
// `validate_branch` authenticated), which is what the legacy accumulator adds (`achieved_target.target()`). Both branches
// share everything up to the fork, so comparing the suffixes orders the totals exactly as the legacy comparison does. The
// comparer takes `ChainHeader`s, a Mimblewimble-typed pair, so each side is presented as a header carrying its height and
// its accumulated work, which is all the comparers read.
use primitive_types::U512;
use tari_common_types::types::{FixedHash, PrivateKey};
use tari_node_components::blocks::{BlockHeader, BlockHeaderAccumulatedData, ChainHeader};
use tari_transaction_components::tari_proof_of_work::{AccumulatedDifficulty, Difficulty};

use super::{AgcStateError, HeaderFacts, Tip};
use crate::{blocks::agc_block::AgcBlock, consensus::chain_strength_comparer::ChainStrengthComparer};

/// The proof that a branch is stronger than the chain it replaces, for exactly one `(tip, fork point, branch)`. **It cannot be
/// constructed outside this module**, and inside it only by [`decide`] (which asks the comparer). `AgcChainState::reorg`
/// takes one, checks that it is about the reorg it was handed ([`AgcStateError::StaleForkChoice`]), and so cannot run without
/// the comparison having been made.
#[derive(Clone, Debug)]
pub struct ForkChoice {
    fork_height: u64,
    replaced_tip: Tip,
    replaced_work: u128,
    replacing_work: u128,
    /// The header hash of every block of the branch, in order: the branch the headers were authenticated for.
    branch_hashes: Vec<FixedHash>,
    /// What authenticating the headers learned, threaded into the apply so each proof of work is verified once.
    pub(super) facts: Vec<HeaderFacts>,
}

impl ForkChoice {
    /// The height the branch forks from.
    pub fn fork_height(&self) -> u64 {
        self.fork_height
    }

    /// The accumulated work above the fork point of the chain being replaced.
    pub fn replaced_work(&self) -> u128 {
        self.replaced_work
    }

    /// The accumulated work above the fork point of the branch replacing it.
    pub fn replacing_work(&self) -> u128 {
        self.replacing_work
    }

    /// `true` if this is the choice made for a reorg of the chain whose tip is `tip` onto exactly `branch` from
    /// `fork_height`: the same tip, the same fork point, the same headers in the same order.
    pub(super) fn is_for(&self, tip: Tip, fork_height: u64, branch: &[AgcBlock], hash_of: impl Fn(&AgcBlock) -> FixedHash) -> bool {
        self.replaced_tip == tip &&
            self.fork_height == fork_height &&
            self.branch_hashes.len() == branch.len() &&
            self.branch_hashes.iter().zip(branch).all(|(h, b)| *h == hash_of(b))
    }
}

/// A header that carries only what a [`ChainStrengthComparer`] reads: a height, and the work accumulated by that height.
/// Builds the synthetic `ChainHeader` the comparer compares. ⚠️ **DW-168 (D-81 §8): `accumulated_monero_randomx_difficulty`
/// is set to the SAME `work` as `total_accumulated_difficulty`, and in a real header those are different quantities.** It is
/// only reached as the comparer's **third** tie-break -- after work *and* height have tied -- so it decides nothing today,
/// but it is fiction in a consensus adapter and is logged rather than left for someone to discover.
fn presented(height: u64, hash: FixedHash, work: u128) -> Option<ChainHeader> {
    let mut header = BlockHeader::new(0);
    header.height = height;
    header.prev_hash = hash;
    let accumulated = BlockHeaderAccumulatedData {
        hash: header.hash(),
        total_kernel_offset: PrivateKey::default(),
        achieved_difficulty: Difficulty::min(),
        total_accumulated_difficulty: U512::from(work),
        // A zero work (a reorg that replaces nothing) is below the difficulty floor; the total above is what decides.
        accumulated_monero_randomx_difficulty: AccumulatedDifficulty::from_u128(work).unwrap_or_else(|_| AccumulatedDifficulty::min()),
        target_difficulty: Difficulty::min(),
    };
    ChainHeader::try_construct(header, accumulated)
}

/// **The one constructor.** Asks `comparer` whether the branch (its facts, from `validate_branch`) is stronger than the chain
/// it replaces (the targets the chain index holds for the blocks above the fork), and refuses unless the comparer returns
/// `Ordering::Greater`, exactly as `swap_to_highest_pow_chain` requires.
///
/// ⛔ **What "stronger" means is the COMPARER's business, not this function's, and it is not only accumulated work.**
/// The node's production comparer (`base_node_consensus_manager.rs`) is
/// `by_accumulated_difficulty().then().by_height().then().by_monero_randomx_difficulty()`, so:
///
/// - equal work **and** equal height and equal randomx work -> `Equal` -> **refused**;
/// - equal work, **greater height** -> `Greater` -> ⛔ **ACCEPTED.** A branch with the same accumulated difficulty and one
///   more block **does** replace the chain, because height is the first tie-break.
///
/// ⚠️ **An earlier version of this comment said "an equal branch is refused", which a reader takes to mean equal WORK is
/// refused. It is not** (D-81 §8, 2026-10-09). This adds no consensus rule: it is upstream Tari's own fork choice, reached
/// through the one `ChainStrengthComparer` (D-63 §1, NFR4). `agc_state` must never re-implement the comparison.
///
/// `force` is honoured only in tests (the pre-existing reorg tests exercise what a reorg *does*, not whether it is heavier;
/// the fork-choice tests do not set it).
#[allow(clippy::too_many_arguments)]
pub(super) fn decide(
    comparer: &dyn ChainStrengthComparer,
    fork_height: u64,
    replaced_tip: Tip,
    replaced_targets: &[u64],
    branch: &[AgcBlock],
    branch_hashes: Vec<FixedHash>,
    facts: Vec<HeaderFacts>,
    force: bool,
) -> Result<ForkChoice, AgcStateError> {
    let replaced_work: u128 = replaced_targets.iter().fold(0u128, |a, t| a.saturating_add(u128::from(*t)));
    let replacing_work: u128 = facts.iter().fold(0u128, |a, f| a.saturating_add(u128::from(f.target)));
    let replacing_height = fork_height.saturating_add(branch.len() as u64);
    let replacing_tip = branch_hashes.last().copied().unwrap_or_default();
    let heavier = is_stronger(
        comparer,
        (replacing_height, replacing_tip, replacing_work),
        (replaced_tip.height, replaced_tip.hash, replaced_work),
    );
    #[cfg(test)]
    let heavier = heavier || force;
    #[cfg(not(test))]
    let _ = force;
    if !heavier {
        return Err(AgcStateError::NotHeavier { replaced: replaced_work, replacing: replacing_work });
    }
    Ok(ForkChoice { fork_height, replaced_tip, replaced_work, replacing_work, branch_hashes, facts })
}

/// **The comparison itself**, both sides as `(height, tip hash, work above the fork point)`: `true` if the comparer says the
/// replacing side is strictly stronger. [`decide`] asks it, and so does the stuck report when it holds headers and no blocks.
pub(super) fn is_stronger(
    comparer: &dyn ChainStrengthComparer,
    replacing: (u64, FixedHash, u128),
    replaced: (u64, FixedHash, u128),
) -> bool {
    match (presented(replacing.0, replacing.1, replacing.2), presented(replaced.0, replaced.1, replaced.2)) {
        (Some(replacing), Some(replaced)) => comparer.compare(&replacing, &replaced) == std::cmp::Ordering::Greater,
        _ => false,
    }
}

/// **The clearing half of the stuck report** (D-62 §2, D-82): `true` if the node's own chain, presented as `(height, tip hash,
/// work above the fork point)`, is **not weaker** than the refused branch `(height, tip hash, work above the same fork point)`
/// by the same comparer `decide` asks. Equal work with a lower height is still weaker (height is the comparer's first
/// tie-break), so the node is still not on the chain it would have switched to.
pub(super) fn reaches(
    comparer: &dyn ChainStrengthComparer,
    current: (u64, FixedHash, u128),
    refused: (u64, FixedHash, u128),
) -> bool {
    match (presented(current.0, current.1, current.2), presented(refused.0, refused.1, refused.2)) {
        (Some(current), Some(refused)) => comparer.compare(&current, &refused) != std::cmp::Ordering::Less,
        _ => false,
    }
}

/// Story 26.10: the fork choice itself, under the comparer every node builds: equal, lighter and heavier branches, at every
/// relation of height.
pub(crate) fn kat_fork_choice(k: &mut crate::blocks::genesis_kats::Kat) {
    let rules = crate::consensus::BaseNodeConsensusManager::for_kats(tari_common::configuration::Network::LocalNet);
    let comparer = rules.chain_strength_comparer();
    let block = AgcBlock { header: crate::blocks::genesis_kats::sample::header(), body: Default::default() };
    let tip = Tip { height: 10, hash: [0x61; 32].into() };
    let cases: [(u64, &[u64], &[u64]); 10] = [
        (9, &[5], &[5]),
        (9, &[5], &[6]),
        (9, &[5], &[4]),
        (9, &[6], &[3, 3]),
        (8, &[3, 3], &[6]),
        (8, &[3, 3], &[3, 4]),
        (8, &[3, 3], &[2, 3]),
        (8, &[u64::MAX, u64::MAX], &[u64::MAX, u64::MAX]),
        (10, &[], &[1]),
        (9, &[1], &[]),
    ];
    for (fork_height, replaced, branch) in cases {
        let facts = branch
            .iter()
            // The adjusted target differs from the target, so a comparison that read the wrong one would show.
            .map(|target| HeaderFacts { timestamp: 1, target: *target, adjusted: target.saturating_mul(3), seed: Vec::new(), seed_is_new: false })
            .collect();
        let blocks: Vec<AgcBlock> = branch.iter().map(|_| block.clone()).collect();
        let hashes: Vec<FixedHash> = branch.iter().enumerate().map(|(i, _)| [i as u8 + 1; 32].into()).collect();
        match decide(comparer, fork_height, tip, replaced, &blocks, hashes, facts, false) {
            Ok(choice) => {
                k.flag(true);
                k.num(choice.fork_height());
                k.num(choice.replaced_work());
                k.num(choice.replacing_work());
            },
            Err(_) => k.flag(false),
        }
    }
    for (current, refused) in [((10u64, 5u128), (10u64, 5u128)), ((10, 5), (11, 5)), ((11, 5), (10, 5)), ((10, 6), (20, 5)), ((10, 4), (10, 5))] {
        k.flag(reaches(comparer, (current.0, [1; 32].into(), current.1), (refused.0, [2; 32].into(), refused.1)));
    }
}
