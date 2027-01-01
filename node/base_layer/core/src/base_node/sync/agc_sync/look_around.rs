// Copyright 2027. The AggoraCoin Project
//
// Before a long catch-up goes on, this node asks its other peers whether they are on the same chain.
//
// A sync takes blocks from one peer. They are valid blocks, but a chain that leaves the network's at a recent block and goes on with long
// gaps between its stamps is cheap to make, and it looks like any other until it is compared. Once the node has taken more of it than it can
// rewind, it cannot come back by itself. So at each stop (`extension_credit.rs`) the sync does this, once the headers it is about to follow have
// passed their gate:
//
//   1. each other peer is asked, in one small message that every node answers, whether it holds the end of the next stretch. An honest first
//      sync ends here: every peer says yes;
//   2. a peer that does not hold it, and claims more work than these headers add up to, must show it: where the chains part, and its headers
//      from there, through the same gate as any header. What counts is the work that passed;
//   3. if that is more, the sync stops where the chains part, and the peer that proved it is asked next.
//
// Nobody else decides anything: the other peer is then synced from as ever, and the engine's fork choice is the only judge of a switch. A peer
// that says nothing, or proves nothing, only costs the time below. A "yes" proves nothing either, but one honest "no" is enough.
use std::{future::Future, sync::Arc, time::Duration};

use futures::{stream::FuturesUnordered, StreamExt};
use tari_common_types::types::FixedHash;
use tokio::{
    sync::OnceCell,
    time::{timeout, Instant},
};

use super::{
    synchronizer::{header_bytes, is_cannot_follow, parent_hash_of, peer_fault_if_refusal},
    AgcSyncError,
    AgcSyncPeer,
    AgcSynchronizer,
    SyncLanes,
    HEADER_ASK_BATCH,
    HEADER_GATE_CHUNK,
    MAX_AGC_FIND_POINTS,
    MAX_AGC_SYNC_HEADERS,
};

/// The most peers asked in one look.
pub const MAX_NEIGHBOURS_ASKED: usize = 24;

/// How long a peer may take for one answer: what the poll gives it for its tip. A peer slower than that is never synced from.
pub const LOOK_ANSWER_LIMIT: Duration = Duration::from_secs(10);

/// How long a look waits, in all, for the proof of ONE peer. The time this node takes to check it is not in it.
pub const LOOK_PROOF_WAIT: Duration = Duration::from_secs(30);

/// The longest look. What is proved by then is remembered by the engine, so the next look goes on from there.
pub const LOOK_LIMIT: Duration = Duration::from_secs(120);

/// The blocks a look declares for the sync's ceiling: [`LOOK_LIMIT`] at the ceiling's own rate of a block every 5 s, so a short sync is not
/// cut for the time its node spent on asking others.
pub const LOOK_DECLARES: u64 = 24;

/// Two chains that part this close to the end of a stretch are left to the ordinary sync: tips differ by a few blocks all the time.
const SHALLOW: u64 = HEADER_ASK_BATCH;

/// The other peers this node can ask, and what it makes of what they showed.
pub trait Neighbours: Send + Sync {
    /// The peers to ask, the ones this node chose first, without `but` (the peer it is syncing from).
    fn others(&self, but: Option<&[u8]>) -> Vec<Arc<dyn AgcSyncPeer>>;
    /// `peer` proved more work than the chain this node was following: it is the one to sync from next.
    fn proved_heavier(&self, peer: &[u8]);
    /// `peer` claimed a better chain and sent something else.
    fn misled(&self, peer: &[u8], why: &AgcSyncError);
}

/// The chain a sync is about to follow: this node's own up to `own_top`, then `headers`, which sit on block `fork` and passed the gate.
/// (`fork` is below `own_top` once some of their blocks are applied.)
pub(super) struct Ahead<'a> {
    pub fork: u64,
    pub own_top: u64,
    pub headers: &'a [Vec<u8>],
}

/// The time a peer has left.
struct Patience(Duration);

impl Patience {
    async fn wait<T>(&mut self, answer: impl Future<Output = Result<T, AgcSyncError>>) -> Result<T, AgcSyncError> {
        let asked = Instant::now();
        let answer = timeout(self.0.min(LOOK_ANSWER_LIMIT), answer).await;
        self.0 = self.0.saturating_sub(asked.elapsed());
        answer.unwrap_or_else(|_| Err(AgcSyncError::Transport("no answer in time".into())))
    }
}

/// The lane clocks stand still while this lives.
struct Paused<'a>(&'a SyncLanes);

impl<'a> Paused<'a> {
    fn new(lanes: &'a SyncLanes) -> Self {
        lanes.look_begins();
        Self(lanes)
    }
}

impl Drop for Paused<'_> {
    fn drop(&mut self) {
        self.0.look_ends();
    }
}

impl AgcSynchronizer {
    /// Look around before the blocks up to `to` are taken. `Some(height)`: another peer proved a chain with more work, and it parts from the
    /// one ahead after this height.
    pub(super) async fn look_around(
        &self,
        neighbours: &dyn Neighbours,
        ahead: &Ahead<'_>,
        to: u64,
        from: Option<&[u8]>,
        lanes: &SyncLanes,
    ) -> Option<u64> {
        let others = neighbours.others(from);
        if others.is_empty() {
            return None;
        }
        let _paused = Paused::new(lanes);
        lanes.declare(LOOK_DECLARES);
        let weight = OnceCell::new();
        let weight = &weight;
        let mut asked = FuturesUnordered::new();
        for peer in others.iter().take(MAX_NEIGHBOURS_ASKED) {
            asked.push(async move { (peer.origin().unwrap_or_default(), self.ask(peer.as_ref(), ahead, to, weight).await) });
        }
        let until = Instant::now() + LOOK_LIMIT;
        loop {
            match tokio::time::timeout_at(until, asked.next()).await {
                Ok(Some((peer, Ok(Some(parts_at))))) => {
                    log::warn!(
                        target: "agc::sync",
                        "the blocks above {parts_at} are not taken from this peer: another peer proved a chain with more work that parts from it there, and is asked next"
                    );
                    neighbours.proved_heavier(&peer);
                    return Some(parts_at);
                },
                Ok(Some((_, Ok(None)))) => {},
                Ok(Some((peer, Err(e)))) => {
                    log::debug!(target: "agc::sync", "a peer asked about the chain ahead showed nothing: {e}");
                    if matches!(e, AgcSyncError::PeerFault(_) | AgcSyncError::BadProofOfWork(_)) {
                        neighbours.misled(&peer, &e);
                    }
                },
                // Everybody has answered, or has had the time to.
                Ok(None) | Err(_) => return None,
            }
        }
    }

    /// What one peer shows against the chain ahead: `Some(height)` where a heavier chain of its parts from it, `None` for nothing better.
    async fn ask(&self, peer: &dyn AgcSyncPeer, ahead: &Ahead<'_>, to: u64, weight: &OnceCell<Option<u128>>) -> Result<Option<u64>, AgcSyncError> {
        let mut patience = Patience(LOOK_PROOF_WAIT);
        let to = to.min(ahead.last_known());
        let near = to.saturating_sub(SHALLOW);
        let heights = if near == to { vec![to] } else { vec![to, near] };
        if self.held_by(peer, ahead, &heights, &mut patience).await?.is_some() {
            return Ok(None);
        }
        let Some(claim) = patience.wait(peer.tip_claim()).await? else { return Ok(None) };
        let Some(whole) = *weight.get_or_try_init(|| self.weigh_ahead(ahead)).await? else { return Ok(None) };
        // A claim is free, so it starts nothing but the asking for a proof; without one there is nothing to prove.
        if claim.work.is_none_or(|w| w <= whole) {
            return Ok(None);
        }
        let Some(parts_at) = self.parts_at(peer, ahead, near, &mut patience).await? else { return Ok(None) };
        let Some(tip) = self.drive(|d| d.tip()).await? else { return Ok(None) };
        // The chain ahead may be a branch off this node's own, and the peer on this node's own. The engine weighs only what this node does not
        // hold, so the peer's headers are weighed from the last block it shares with this node.
        let base = if parts_at == ahead.own_top && tip.height > ahead.own_top {
            let own = Ahead { fork: tip.height, own_top: tip.height, headers: &[] };
            self.parts_at(peer, &own, tip.height + 1, &mut patience).await?.unwrap_or(parts_at)
        } else {
            parts_at.min(ahead.own_top)
        };
        self.proves_more(peer, ahead, base, parts_at, claim.height, whole, &mut patience).await.map(|more| more.then_some(parts_at))
    }

    /// The first of `heights` (highest first) whose block of the chain ahead the peer holds.
    async fn held_by(&self, peer: &dyn AgcSyncPeer, ahead: &Ahead<'_>, heights: &[u64], patience: &mut Patience) -> Result<Option<u64>, AgcSyncError> {
        let mut points: Vec<(u64, FixedHash)> = Vec::with_capacity(heights.len());
        for h in heights {
            if let Some(hash) = self.hash_ahead(ahead, *h).await? {
                points.push((*h, hash));
            }
        }
        if points.is_empty() {
            return Ok(None);
        }
        match patience.wait(peer.find_split(points)).await? {
            Some(h) if !heights.contains(&h) => Err(AgcSyncError::PeerFault(format!("a fork point ({h}) that is not one of the points sent"))),
            held => Ok(held),
        }
    }

    /// Where the peer's chain parts from the chain ahead, below `not_held`: the sparse points of a sync's split search first, then points
    /// spread evenly over what is left. A message takes many points, so this is two or three questions, not one for each halving: a peer on a
    /// slow link must be able to answer them all in time.
    async fn parts_at(&self, peer: &dyn AgcSyncPeer, ahead: &Ahead<'_>, not_held: u64, patience: &mut Patience) -> Result<Option<u64>, AgcSyncError> {
        let mut heights: Vec<u64> =
            (0..u64::BITS).map_while(|i| 1u64.checked_shl(i).and_then(|step| not_held.checked_sub(step))).take(MAX_AGC_FIND_POINTS - 1).collect();
        if heights.last().is_some_and(|h| *h != 0) {
            heights.push(0);
        }
        // Not even the genesis: another chain altogether, which the sync says when it is that peer's turn.
        let Some(mut held) = self.held_by(peer, ahead, &heights, patience).await? else { return Ok(None) };
        let mut above = heights.iter().rev().copied().find(|h| *h > held).unwrap_or(not_held);
        while above - held > 1 {
            let step = (above - held).div_ceil(MAX_AGC_FIND_POINTS as u64);
            let between: Vec<u64> = (1..MAX_AGC_FIND_POINTS as u64).map(|i| held + i * step).take_while(|h| *h < above).collect();
            let highest_first: Vec<u64> = between.iter().rev().copied().collect();
            match self.held_by(peer, ahead, &highest_first, patience).await? {
                Some(h) => {
                    above = between.iter().copied().find(|b| *b > h).unwrap_or(above);
                    held = h;
                },
                None => above = between[0],
            }
        }
        Ok(Some(held))
    }

    /// Do the peer's headers above `parts_at` carry more work than the chain ahead does? They are asked for in the sync's batches and gated in
    /// its chunks, so a peer without the work costs this node one proof of work, and the asking stops as soon as the answer is yes. `base` is
    /// the block of this node's own chain they are weighed above.
    #[allow(clippy::too_many_arguments)]
    async fn proves_more(
        &self,
        peer: &dyn AgcSyncPeer,
        ahead: &Ahead<'_>,
        base: u64,
        parts_at: u64,
        claimed_height: u64,
        whole: u128,
        patience: &mut Patience,
    ) -> Result<bool, AgcSyncError> {
        // The engine judges a branch on one of this node's own blocks, so the headers both chains share come first.
        let Some(below) = self.work_at_opt(base).await else { return Ok(false) };
        let mut branch: Vec<Vec<u8>> = ahead.between(base, parts_at).to_vec();
        let shared = branch.len() as u64;
        let last = claimed_height.min(base + MAX_AGC_SYNC_HEADERS);
        let not_held = ahead.header_above(parts_at).filter(|_| base <= parts_at);
        let mut gated = shared;
        while base + (branch.len() as u64) < last {
            let next = base + branch.len() as u64 + 1;
            let count = HEADER_ASK_BATCH.min(last - next + 1);
            let batch = patience.wait(peer.headers(next, count)).await?;
            if batch.is_empty() {
                return Err(AgcSyncError::PeerFault(format!("no header {next} though its chain was said to hold it")));
            }
            if batch.len() as u64 > count {
                return Err(AgcSyncError::PeerFault("more headers than were asked for".into()));
            }
            for m in batch {
                branch.push(header_bytes(m)?);
            }
            if not_held.is_some() && not_held == branch.get(shared as usize) {
                return Err(AgcSyncError::PeerFault(format!("it said it does not hold block {} and served its header", parts_at + 1)));
            }
            while gated < branch.len() as u64 {
                gated = (gated + HEADER_GATE_CHUNK).min(branch.len() as u64);
                let (headers, origin) = (branch[..gated as usize].to_vec(), peer.origin());
                match self.drive(move |d| d.weigh_headers_from(base, headers, origin)).await {
                    Ok(Some(work)) if below.saturating_add(work) > whole => return Ok(true),
                    Ok(Some(_)) => {},
                    Ok(None) => return Ok(false),
                    // It parts from us deeper than we can go back: asking no further can help, and the sync raises that alarm itself.
                    Err(AgcSyncError::Driver(e)) if is_cannot_follow(&e) => return Ok(false),
                    Err(e) => return Err(peer_fault_if_refusal(e)),
                }
            }
        }
        Ok(false)
    }

    /// The work of the whole chain ahead. `None` when the driver keeps none: then nothing can be compared.
    async fn weigh_ahead(&self, ahead: &Ahead<'_>) -> Result<Option<u128>, AgcSyncError> {
        let Some(below) = self.work_at_opt(ahead.own_top).await else { return Ok(None) };
        let (top, headers) = (ahead.own_top, ahead.between(ahead.own_top, ahead.fork + ahead.headers.len() as u64).to_vec());
        let above = self.drive(move |d| d.weigh_headers_from(top, headers, None)).await?;
        Ok(above.map(|work| below.saturating_add(work)))
    }

    async fn hash_ahead(&self, ahead: &Ahead<'_>, height: u64) -> Result<Option<FixedHash>, AgcSyncError> {
        if height <= ahead.own_top {
            return self.drive(move |d| d.hash_at(height)).await;
        }
        Ok(ahead.header_above(height).and_then(|h| parent_hash_of(h)))
    }
}

impl Ahead<'_> {
    /// The highest block whose hash is known: a header names the hash of its parent, so the last one's own is not.
    fn last_known(&self) -> u64 {
        (self.fork + self.headers.len() as u64).saturating_sub(1).max(self.own_top)
    }

    /// The header of block `height + 1`.
    fn header_above(&self, height: u64) -> Option<&Vec<u8>> {
        height.checked_sub(self.fork).and_then(|i| self.headers.get(i as usize))
    }

    /// The headers of the blocks above `from`, up to `to`.
    fn between(&self, from: u64, to: u64) -> &[Vec<u8>] {
        let index = |h: u64| (h.saturating_sub(self.fork) as usize).min(self.headers.len());
        &self.headers[index(from)..index(to).max(index(from))]
    }
}
