// Copyright 2026. The AggoraCoin Project
//
// Which blocks a running sync has more behind. A sync applies its blocks one by one, and each is this node's tip until the next, so the
// block push (`agc_block_relay.rs`) cannot tell a catch-up from new blocks by the tip alone: a node that caught up announced the chain to
// every peer, block by block. The sync's peer is watched here: what it is asked for says which blocks have more behind them.
//
// A block is known by its HEADER, never by when or how it was applied, so a block this node mined (or another chain's block at the same
// height) is never taken for one of the sync's. The headers are the authenticated ones of the round, and they are noted before the block is
// asked for, so before it can be applied.
//
// It lives here and not beside the push because it names the block types, which only this side of the node may.
use std::{
    collections::HashSet,
    sync::{Mutex, MutexGuard},
};

use tari_common_types::types::FixedHash;
use tokio::sync::Notify;

use super::{AgcSyncError, AgcSyncPeer, AgcTipClaim, BlockAsk, SyncLanes};
use crate::{blocks::agc_block::AgcBlock, proto};

/// What the sync that holds the gate still has to bring: one per sync gate.
#[derive(Default)]
pub struct CatchUp {
    run: Mutex<Run>,
    ended: Notify,
}

#[derive(Default)]
struct Run {
    /// Counts the syncs, so a sync that was dropped late cannot end the one that came after it.
    number: u64,
    /// The mining hashes of the blocks asked for that are not the last of their round. Bounded by the sync's own rounds and branch length.
    behind: HashSet<FixedHash>,
}

impl CatchUp {
    fn run(&self) -> MutexGuard<'_, Run> {
        self.run.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `peer`, for one sync: it ends when the returned value is dropped.
    pub fn watch<'a>(&'a self, peer: &'a dyn AgcSyncPeer) -> Watched<'a> {
        let mut run = self.run();
        run.number += 1;
        run.behind.clear();
        Watched { peer, catch_up: self, number: run.number }
    }

    /// Does the running sync have more blocks to bring after this one? `false` for any block that is not one of its own.
    pub fn has_more_behind(&self, block: &[u8]) -> bool {
        mining_hash_of(block).is_some_and(|h| self.run().behind.contains(&h))
    }

    /// Resolves when a sync has ended since it was last awaited (one waiter; a permit is kept, so no end is lost).
    pub async fn ended(&self) {
        self.ended.notified().await
    }

    /// Note the headers of the blocks about to be asked for, except the round's last: nothing is behind that one.
    fn note(&self, number: u64, ask: &BlockAsk<'_>) {
        let from = usize::try_from(ask.start.saturating_sub(ask.fork.saturating_add(1))).unwrap_or(usize::MAX);
        let to = from.saturating_add(usize::try_from(ask.count).unwrap_or(usize::MAX)).min(ask.headers.len().saturating_sub(1));
        let hashes: Vec<FixedHash> = ask.headers.get(from..to).unwrap_or_default().iter().filter_map(|h| mining_hash_of(h)).collect();
        let mut run = self.run();
        if run.number == number {
            run.behind.extend(hashes);
        }
    }
}

/// The mining hash of the header at the front of these bytes (a header alone, or a whole block).
fn mining_hash_of(bytes: &[u8]) -> Option<FixedHash> {
    AgcBlock::decode_header(bytes).ok().map(|(header, _)| header.mining_hash())
}

/// A sync's peer, unchanged, that notes what it is asked for.
pub struct Watched<'a> {
    peer: &'a dyn AgcSyncPeer,
    catch_up: &'a CatchUp,
    number: u64,
}

impl Drop for Watched<'_> {
    fn drop(&mut self) {
        let mut run = self.catch_up.run();
        if run.number == self.number {
            run.behind.clear();
            drop(run);
            self.catch_up.ended.notify_one();
        }
    }
}

// Every method is passed on, the defaulted ones too: a default here would take away what the inner peer does.
#[async_trait::async_trait]
impl AgcSyncPeer for Watched<'_> {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        self.peer.tip().await
    }

    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        self.peer.tip_claim().await
    }

    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        self.peer.find_split(points).await
    }

    async fn headers(&self, start_height: u64, count: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        self.peer.headers(start_height, count).await
    }

    async fn headers_credited(&self, start_height: u64, count: u64, lanes: &SyncLanes) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        self.peer.headers_credited(start_height, count, lanes).await
    }

    async fn blocks(&self, start_height: u64, count: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        self.peer.blocks(start_height, count).await
    }

    async fn blocks_authenticated(&self, ask: &BlockAsk<'_>) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        self.catch_up.note(self.number, ask);
        self.peer.blocks_authenticated(ask).await
    }

    fn origin(&self) -> Option<Vec<u8>> {
        self.peer.origin()
    }
}
