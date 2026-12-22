//! **Test-only reference implementation of the LEGACY difficulty-window walk** (Story 2.6t, D-111 condition 4).
//!
//! This is `target_difficulty_for_next_block` and its helpers, copied VERBATIM (apart from visibility, and the blanket
//! `impl ChainHeaderSource for BlockchainBackend`, which has no implementer left) from the deleted
//! `chain_storage/blockchain_database.rs` (`git show be5dabc:node/base_layer/core/src/chain_storage/blockchain_database.rs`).
//! It is the INDEPENDENT oracle that DW-115 (Story 2.6i) and DW-229 compare `AgcChainState::target_for` against; deleting it
//! with the legacy database would have deleted the only independent check of AGC's difficulty, which is a chain-split
//! question. It is test-only, reads no database, and is called by no production path. Never edit it to make a
//! differential test pass.

#![allow(clippy::arithmetic_side_effects)]

use tari_common_types::types::HashOutput;
use tari_node_components::blocks::ChainHeader;
use tari_transaction_components::{
    consensus::ConsensusConstants,
    tari_proof_of_work::{Difficulty, PowAlgorithm},
};
use tari_utilities::epoch_time::EpochTime;

use crate::{
    chain_storage::ChainStorageError,
    consensus::BaseNodeConsensusManager,
    proof_of_work::{MAX_BACKOFF_RUN_LOOKBACK, PowBackoffTracker, TargetDifficultyWindow, adjust_target},
};

/// One header that belongs in a difficulty window, plus its position in the walk so that the backoff run can be
/// replayed over it in the right order.
struct WindowHeader {
    /// Index into [`DifficultyWindowWalk::algos`]
    index: usize,
    height: u64,
    algo: PowAlgorithm,
    timestamp: EpochTime,
    target_difficulty: Difficulty,
}

/// The result of walking the chain backwards far enough to fill the difficulty window(s).
///
/// Only the PoW algorithm of each walked header is retained (one byte each), because that is all the backoff run
/// needs; the full headers are deliberately *not* buffered. The walk can run all the way to genesis when one
/// permitted algorithm is under-mined, so buffering whole headers would make this a memory amplification vector for
/// any caller reachable over gRPC.
struct DifficultyWindowWalk {
    /// PoW algorithm of every walked header, newest first.
    algos: Vec<PowAlgorithm>,
    /// The headers that belong in a difficulty window, newest first. Bounded by `algo count * window capacity`.
    window: Vec<WindowHeader>,
}

/// The single database operation the difficulty window walk needs. Factored into its own trait so that the walk and
/// its replay - which are consensus critical and must agree with the incremental header sync path - can be tested
/// against an in-memory chain.
pub(crate) trait ChainHeaderSource {
    fn fetch_chain_header(&self, hash: &HashOutput) -> Result<ChainHeader, ChainStorageError>;
}

/// Walks the chain backwards from `start_header`, recording the PoW algorithm of every header and the data of the
/// headers that belong in a difficulty window, plus [`MAX_BACKOFF_RUN_LOOKBACK`] further headers of lookback.
///
/// The lookback is what makes the TIP-RFC-MT-0004 backoff modifier of the *oldest* window entry exact: if the whole
/// lookback is a single algorithm, the run is at least `MAX_BACKOFF_RUN_LOOKBACK + 1` long and the modifier is capped
/// anyway, so no deeper walk is ever required.
fn walk_difficulty_window<T, F>(
    db: &T,
    start_header: ChainHeader,
    mut take: F,
) -> Result<DifficultyWindowWalk, ChainStorageError>
where
    T: ChainHeaderSource + ?Sized,
    // Returns (belongs in a window, all windows are now full)
    F: FnMut(PowAlgorithm) -> (bool, bool),
{
    let mut walk = DifficultyWindowWalk {
        algos: Vec::new(),
        window: Vec::new(),
    };
    let mut header = start_header;
    let mut prev_hash;
    loop {
        let algo = header.header().pow_algo();
        let (in_window, is_full) = take(algo);
        if in_window {
            walk.window.push(WindowHeader {
                index: walk.algos.len(),
                height: header.height(),
                algo,
                timestamp: header.header().timestamp(),
                target_difficulty: header.accumulated_data().target_difficulty,
            });
        }
        walk.algos.push(algo);
        let height = header.height();
        prev_hash = header.header().prev_hash;
        if height == 0 || is_full {
            break;
        }
        header = db.fetch_chain_header(&prev_hash)?;
    }

    let mut height = header.height();
    for _ in 0..MAX_BACKOFF_RUN_LOOKBACK {
        if height == 0 {
            break;
        }
        header = db.fetch_chain_header(&prev_hash)?;
        walk.algos.push(header.header().pow_algo());
        height = header.height();
        prev_hash = header.header().prev_hash;
    }

    Ok(walk)
}

/// Replays a backward walk oldest -> newest, so that each window entry's backoff modifier is derived from its own
/// predecessors, and hands each window entry to `add`. Returns the seeded tracker.
fn replay_difficulty_window<F>(
    walk: &DifficultyWindowWalk,
    mut add: F,
) -> Result<PowBackoffTracker, ChainStorageError>
where
    F: FnMut(&WindowHeader, &PowBackoffTracker) -> Result<(), ChainStorageError>,
{
    let mut tracker = PowBackoffTracker::new();
    let mut window = walk.window.iter().rev().peekable();
    for (index, algo) in walk.algos.iter().enumerate().rev() {
        if window.peek().is_some_and(|entry| entry.index == index) {
            let entry = window.next().expect("just peeked");
            add(entry, &tracker)?;
        }
        tracker.push(*algo);
    }
    Ok(tracker)
}

pub(crate) fn target_difficulty_for_next_block<T: ChainHeaderSource + ?Sized>(
    db: &T,
    consensus_manager: &BaseNodeConsensusManager,
    pow_algo: PowAlgorithm,
    current_block_hash: &HashOutput,
) -> Result<TargetDifficultyWindow, ChainStorageError> {
    let start_header = db.fetch_chain_header(current_block_hash)?;
    let next_height = start_header.height().saturating_add(1);
    let constants = consensus_manager.consensus_constants(next_height);
    let capacity = difficulty_window_capacity(constants)?;
    let mut target_difficulties = consensus_manager
        .new_target_difficulty(pow_algo, next_height)
        .map_err(ChainStorageError::UnexpectedResult)?;

    // Pass 1: walk backwards, marking the headers of this algorithm that belong in the window.
    let mut count = 0usize;
    let walk = walk_difficulty_window(db, start_header, |algo| {
        let in_window = algo == pow_algo && count < capacity;
        if in_window {
            count = count.saturating_add(1);
        }
        (in_window, count >= capacity)
    })?;

    // Pass 2: replay oldest -> newest so that each block's backoff modifier is derived from its own predecessors.
    let tracker = replay_difficulty_window(&walk, |entry, tracker| {
        let header_constants = consensus_manager.consensus_constants(entry.height);
        let modifier = tracker.modifier_for(entry.algo, header_constants.pow_backoff_cap());
        let adjusted_target = adjust_target(
            entry.target_difficulty,
            modifier,
            header_constants.min_pow_difficulty(entry.algo),
            header_constants.max_pow_difficulty(entry.algo),
        );
        // LWMA works with the "newest" value being at the back of the array
        target_difficulties.add_back(entry.timestamp, entry.target_difficulty, adjusted_target);
        Ok(())
    })?;
    target_difficulties.set_next_modifier(tracker.modifier_for(pow_algo, constants.pow_backoff_cap()));

    Ok(target_difficulties)
}

fn difficulty_window_capacity(constants: &ConsensusConstants) -> Result<usize, ChainStorageError> {
    Ok(usize::try_from(constants.difficulty_block_window())
        .map_err(|e| ChainStorageError::UnexpectedResult(format!("difficulty block window exceeds usize::MAX: {e}")))?
        .saturating_add(1))
}
