// Copyright 2026. The AggoraCoin Project
//
// Story 2.6j (D-105): **a block announced by a peer, handed to the entry points Story 2.6f built.**
//
// Tari's `InboundNodeCommsHandlers::handle_new_block_message` is Mimblewimble-typed end to end (`NewBlock` carries kernels and
// outputs, the block is rebuilt from the mempool); none of it can carry an `AgcBlock`. This is the additive twin: a peer's block
// as BYTES (the consensus encoding, Story 2.6a), classified by its header alone and then either applied through
// `ChainModelDriver::apply_block_bytes` (the engine authenticates the proof of work before it decodes a payment: I-10) or
// reported as needing a sync. It touches no Tari type and no Tari path; with the driver slot empty (flag false) it is never built.
//
// Story 9.10 (D-139): the transport is method 8 of `t/agcsync/1` (`push_agc_block`), which is this handler's caller. The propagation
// onward is the HOST's: it publishes every block it applies as its tip on a bounded queue (`ChainModelDriver::block_relay_queue`),
// so a block that arrives as `Added` is relayed and one that is `AlreadyKnown` is not.
use std::sync::Arc;

use tari_common::configuration::Network;
use tokio::task;

use crate::{
    blocks::agc_block::{AgcBlock, AgcBlockHeader},
    chain_storage::{
        agc_state::{MAX_BRANCH_LEN, MAX_REWIND_DEPTH},
        chain_model_driver::{ChainModelDriver, DrivenBlock, DrivenTip, DriverError},
    },
};

/// What became of a block a peer announced.
#[derive(Debug)]
pub enum AgcAnnounceOutcome {
    /// It built on our tip, its proof of work and body passed, and it is our tip now. The caller may propagate it.
    Added(DrivenBlock),
    /// We already hold exactly this block. Nothing was done.
    AlreadyKnown,
    /// It does not build on our tip but is within a fork this node could take: ask the announcing peer to sync. The header was NOT
    /// authenticated (its parent is not our tip, so its target is not computable here): nothing but a header decode was spent, and
    /// the sync authenticates every header's proof of work before it downloads a body.
    NeedsSync { announced_height: u64 },
    /// It is deeper than the deepest fork this node will take (`MAX_REWIND_DEPTH`): dropped without further work.
    TooOld,
    /// Its height is more than one branch's worth (`MAX_BRANCH_LEN`) above our tip: a sync would take it in rounds anyway, and an
    /// announcement with an absurd height is not a reason to start one. Dropped without further work.
    TooFarAhead,
}

#[derive(Debug, thiserror::Error)]
pub enum AgcAnnounceError {
    /// **Story 9.10 (DW-345):** the block is longer than any valid block this chain could take at the next height (Story 17.18:
    /// `max_block_bytes` on the fee weight plus the largest header, never above the ceiling): the sender's fault, found from the
    /// length alone, before a byte is decoded.
    #[error("the block is {bytes} bytes, above the {max} a valid block can take at this chain's next height (max_block_bytes plus the largest header)")]
    OverTheByteCap { bytes: u128, max: u128 },
    /// The bytes are not a block (or not one header): the sender's fault.
    #[error("not an AGC block: {0}")]
    Malformed(String),
    /// The engine refused a block that built on our tip when it was applied: the sender's fault.
    #[error(transparent)]
    Refused(DriverError),
    /// This node's own chain model failed (unavailable, no genesis, a store fault): NOT the sender's fault.
    #[error("this node's AGC chain model failed: {0}")]
    Local(DriverError),
    #[error("a task failed: {0}")]
    Task(String),
}

/// The handler: one per node, holding the chain model's driver and the network its hashes are taken for.
pub struct AgcAnnounceHandler {
    driver: Arc<dyn ChainModelDriver>,
    network: Network,
    max_rewind_depth: u64,
}

impl AgcAnnounceHandler {
    pub fn new(driver: Arc<dyn ChainModelDriver>, network: Network) -> Self {
        Self { driver, network, max_rewind_depth: MAX_REWIND_DEPTH }
    }

    /// A lower fork depth bound (tests).
    pub fn with_max_rewind_depth(mut self, depth: u64) -> Self {
        self.max_rewind_depth = depth;
        self
    }

    async fn drive<T: Send + 'static>(
        &self,
        f: impl FnOnce(&dyn ChainModelDriver) -> Result<T, DriverError> + Send + 'static,
    ) -> Result<T, AgcAnnounceError> {
        let driver = self.driver.clone();
        task::spawn_blocking(move || f(driver.as_ref()))
            .await
            .map_err(|e| AgcAnnounceError::Task(e.to_string()))?
            .map_err(AgcAnnounceError::Local)
    }

    /// Handle one announced block, given as the bytes the consensus codec writes.
    pub async fn handle_new_block_bytes(&self, bytes: Vec<u8>) -> Result<AgcAnnounceOutcome, AgcAnnounceError> {
        self.handle_new_block_bytes_from(bytes, None).await
    }

    /// [`handle_new_block_bytes`](Self::handle_new_block_bytes), told which peer pushed the block (Story 9.10), so the host's relay does
    /// not send it back there.
    pub async fn handle_new_block_bytes_from(
        &self,
        bytes: Vec<u8>,
        from_peer: Option<Vec<u8>>,
    ) -> Result<AgcAnnounceOutcome, AgcAnnounceError> {
        // The ceiling on the input, from its length, before a single byte is read as a header. (The tighter cap that follows the chain's
        // own median, `max_block_bytes` on the FEE WEIGHT, is the engine's: judged at apply, once the header is decoded, before the proof of work.)
        if bytes.len() as u128 > phase1_math::BLOCK_CEILING_BYTES {
            return Err(AgcAnnounceError::Malformed(format!("{} bytes is above the block ceiling", bytes.len())));
        }
        // **Story 9.10 (DW-345's bound half):** then this chain's OWN bound for the next height (from the width windows), still from the
        // length alone. Story 17.18: the width rule is on the fee weight, so a VALID block can be longer than `max_block_bytes` by its
        // header: the bound is `max_whole_block_bytes`. The exact fee-weight cap and the proof of work follow inside the apply, before any
        // payment is built.
        let max = self.drive(|d| d.max_whole_block_bytes()).await?;
        if bytes.len() as u128 > max {
            return Err(AgcAnnounceError::OverTheByteCap { bytes: bytes.len() as u128, max });
        }
        // The header alone, decoded once and bounded by the ceiling: no payment is built here.
        let (header, _) = AgcBlock::decode_header(&bytes).map_err(|e| AgcAnnounceError::Malformed(e.to_string()))?;
        match self.classify_header(&header).await? {
            HeaderClass::AlreadyKnown => Ok(AgcAnnounceOutcome::AlreadyKnown),
            HeaderClass::BuildsOnTip(tip) => {
                match self.drive(move |d| d.apply_block_bytes_from(bytes, from_peer)).await {
                    Ok(applied) => {
                        if let Some(credit) = self.driver.extension_credit() {
                            credit.spend(1);
                        }
                        Ok(AgcAnnounceOutcome::Added(applied))
                    },
                    // A refusal BY THE MODEL is the sender's fault only if our tip is still the one the block was built on: another
                    // path (a sync) may have moved it between the read above and the apply, and an honest block then fails to chain.
                    Err(AgcAnnounceError::Local(e @ DriverError::Model(_))) => {
                        let now = self.drive(|d| d.tip()).await?;
                        if now == Some(tip) {
                            Err(AgcAnnounceError::Refused(e))
                        } else {
                            Ok(AgcAnnounceOutcome::NeedsSync { announced_height: header.height })
                        }
                    },
                    Err(e) => Err(e),
                }
            },
            HeaderClass::TooOld => Ok(AgcAnnounceOutcome::TooOld),
            HeaderClass::TooFarAhead => Ok(AgcAnnounceOutcome::TooFarAhead),
            HeaderClass::NeedsSync => Ok(AgcAnnounceOutcome::NeedsSync { announced_height: header.height }),
        }
    }

    /// ⭐ **Story 4.7: what an announced HEADER is to this node, from the header alone** (the first half of [`handle_new_block_bytes_from`], moved so the
    /// compact push (method 9) classifies a block the same way before it decodes an item or fetches a payment). Reads the tip and, for a height at or
    /// below it, the hash held there. Nothing is applied and no proof of work is checked here.
    pub async fn classify_header(&self, header: &AgcBlockHeader) -> Result<HeaderClass, AgcAnnounceError> {
        let hash = header.hash_for_network(self.network);
        let tip = self
            .drive(|d| d.tip())
            .await?
            .ok_or_else(|| AgcAnnounceError::Local(DriverError::Unavailable("this node's AGC chain has no genesis".into())))?;
        if header.height <= tip.height {
            let height = header.height;
            let known = self.drive(move |d| d.hash_at(height)).await?;
            if known == Some(hash) {
                return Ok(HeaderClass::AlreadyKnown);
            }
        }
        if header.height == tip.height.saturating_add(1) && header.prev_hash == tip.hash {
            // A push is applied with no look at other peers, so a long chain could come in block by block. After as many blocks as a sync may
            // take unasked, the sync takes this one, and asks the others first.
            if self.driver.extension_credit().is_some_and(|credit| credit.is_spent()) {
                return Ok(HeaderClass::NeedsSync);
            }
            return Ok(HeaderClass::BuildsOnTip(tip));
        }
        if tip.height.saturating_sub(header.height) > self.max_rewind_depth {
            return Ok(HeaderClass::TooOld);
        }
        if header.height.saturating_sub(tip.height) > MAX_BRANCH_LEN {
            return Ok(HeaderClass::TooFarAhead);
        }
        Ok(HeaderClass::NeedsSync)
    }
}

/// ⭐ **Story 4.7: the class of an announced header** (see [`AgcAnnounceHandler::classify_header`]).
#[derive(Debug)]
pub enum HeaderClass {
    /// We hold exactly this block.
    AlreadyKnown,
    /// It builds on our tip (this one): the only class whose proof of work this node checks and whose body it takes.
    BuildsOnTip(DrivenTip),
    /// A branch or a gap, or the next of too many blocks taken without a look at other peers: ask the announcing peer to sync.
    NeedsSync,
    /// Deeper than the deepest fork this node will take.
    TooOld,
    /// More than one branch's worth above our tip.
    TooFarAhead,
}
