// Copyright 2026. The AggoraCoin Project
//
// Story 2.10 (D-115): **the gate in front of the kept-block write-ahead.** The host stages a block's bytes on disk BEFORE the engine
// commits it, so what it stages must already have paid for it: only bytes whose HEADER passes the engine's own header-first check
// (the chain, and the proof of work: `AgcChainState::check_headers_bytes`, no payment read) AND whose body is the one that header
// commits to (`body_root`, checked only after the proof of work has cleared) are staged. A junk block costs no disk write (I-10): without
// the `body_root` check one authentic header could be resent with any number of junk bodies, each costing a staged write and two fsyncs
// for no new proof of work. This module only cuts a block's bytes into its header and asks the engine; it decides nothing itself, and it names the
// block type here so that `chain_storage::agc_selector` does not.
use crate::{
    blocks::agc_block::AgcBlock,
    chain_storage::agc_state::{AgcChainState, AgcStateError, PaymentCheck},
};

/// The canonical bytes of the header at the front of `block`, or `None` if they do not begin with a canonical header.
pub fn header_bytes_of(block: &[u8]) -> Option<Vec<u8>> {
    let (_, rest) = AgcBlock::decode_header(block).ok()?;
    Some(block[..block.len() - rest.len()].to_vec())
}

/// Whether `block` decodes and its body is the one its header's `body_root` commits to. Called only after the header's proof of work
/// has cleared (the decode is not free to an unauthenticated sender).
fn body_matches_header<V: PaymentCheck>(state: &AgcChainState<V>, block: &[u8]) -> bool {
    AgcBlock::from_bytes(block).is_ok_and(|b| b.check_body_root_for_network(state.network()).is_ok())
}

/// What the gate found in a pushed block (Story 12.18, V12.2-2).
#[derive(Debug)]
pub enum BlockGate {
    /// The header chains, carries its proof of work, and the body is the header's: stage it.
    Pass,
    /// Refused for any other reason: nothing is staged, and the engine judges the block and refuses it exactly as before.
    Refused,
    /// The header's proof of work FAILED (the engine's own verdict, from the engine's own function). The failed verdict is never cached, so the
    /// engine would measure the same header again at the cost of a second RandomX hash: the host skips it and answers with this error, which
    /// is the error the engine would have returned, so the sender's ban class (`BadProofOfWork`) is decided on the same value.
    PowRefused(AgcStateError),
}

/// [`BlockGate`] for `block` on top of the block at `tip_height`. The bad-block list is asked FIRST, as `apply_block_bytes` asks it.
pub fn block_header_gate<V: PaymentCheck>(state: &AgcChainState<V>, tip_height: u64, block: &[u8]) -> BlockGate {
    // Story 2.15 (DW-309, I-10): a resend of a refused block stages nothing.
    if state.is_bad_block_bytes(block) {
        return BlockGate::Refused;
    }
    // Story 17.18: the size rules BEFORE the proof of work. A push may now be a header longer than `max_block_bytes(M)`, and the engine refuses
    // an over-cap block WITHOUT listing it or banning for it, so a `Pass` would cost a staged write and two fsyncs on every resend, and a
    // header check first would cost a RandomX hash on every resend (I-10).
    if !state.received_bytes_within_caps(block) {
        return BlockGate::Refused;
    }
    let Some(header) = header_bytes_of(block) else { return BlockGate::Refused };
    match state.check_headers_bytes(tip_height, &[header]) {
        Ok(()) if body_matches_header(state, block) => BlockGate::Pass,
        Ok(()) => BlockGate::Refused,
        // A poisoned or unreadable state is the engine's to report (a machine fault is never a ban): only a healthy state short-circuits (an over-cap block, which is no ban, was refused above).
        Err(e) if e.is_bad_proof_of_work() && state.tip().is_ok() => BlockGate::PowRefused(e),
        Err(_) => BlockGate::Refused,
    }
}

/// What the host does with a pushed block after the gate (Story 12.18): the engine applies it, unless the gate already refused its proof of work, in
/// which case the gate's error is the answer and the header is not measured a second time. ONE function, so the host and its tests run the same
/// decision.
pub fn apply_after_gate<V: PaymentCheck>(
    state: &mut AgcChainState<V>,
    gate: BlockGate,
    block: &[u8],
) -> Result<crate::chain_storage::agc_state::AppliedBlock, AgcStateError> {
    match gate {
        BlockGate::PowRefused(e) => Err(e),
        BlockGate::Pass | BlockGate::Refused => state.apply_block_bytes(block),
    }
}

/// Whether `block`'s header chains onto the block at `tip_height` and carries its proof of work, and its body is the header's.
pub fn block_passes_header_gate<V: PaymentCheck>(state: &AgcChainState<V>, tip_height: u64, block: &[u8]) -> bool {
    matches!(block_header_gate(state, tip_height, block), BlockGate::Pass)
}

/// Whether EVERY header of `branch` chains from the block at `fork_height` and carries its proof of work, and every body is its
/// header's.
pub fn branch_passes_header_gate<V: PaymentCheck>(state: &AgcChainState<V>, fork_height: u64, branch: &[Vec<u8>]) -> bool {
    // Story 2.15 (DW-309): a branch with any listed block stages nothing.
    if branch.iter().any(|b| state.is_bad_block_bytes(b)) {
        return false;
    }
    let headers: Option<Vec<Vec<u8>>> = branch.iter().map(|b| header_bytes_of(b)).collect();
    headers.is_some_and(|h| !h.is_empty() && state.check_headers_bytes(fork_height, &h).is_ok())
        && branch.iter().all(|b| {
            let matches = body_matches_header(state, b);
            // Story 25.4 (DW-2380): a body checked is progress.
            crate::chain_storage::chain_model_watchdog::beat();
            matches
        })
}
