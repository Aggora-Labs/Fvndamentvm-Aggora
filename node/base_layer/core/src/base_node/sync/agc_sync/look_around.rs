// Copyright 2027. The AggoraCoin Project
//
// Before a long catch-up goes on, this node asks its other peers whether they are on the same chain.
//
// A sync takes blocks from one peer. They are valid blocks, but a chain that leaves the network's at some block and goes on with long gaps
// between its stamps is cheap to make, and it looks like any other until it is compared. Once the node has taken more of it than it can
// rewind, it cannot come back by itself. So at each stop (`extension_credit.rs`) the sync does this, once the headers it is about to follow have
// passed their gate:
//
//   1. each other peer is asked, in one small message that every node answers, whether it holds the end of the next stretch. An honest first
//      sync ends here: every peer says yes;
//   2. a peer that does not hold it is in dispute with the peer this node follows, and both must prove their chain by headers. The one that has
//      proven LESS work so far is always the one that must go on. So nothing is decided by how two chains begin: the first blocks of an old
//      cheap branch may well outweigh as many blocks of the network's chain;
//   3. it is over when the one that must go on cannot: its chain has ended, or it falls silent, or a header does not hold. Then all of its chain
//      is lighter than what the other has already proven. Only when that is the peer this node follows does the sync stop where the two part,
//      and the other peer is asked next.
//
// A claim of work is free and decides nothing. What a dispute costs is at most the headers of the lighter chain and as much work of the other
// one, and every header was mined. No block is taken while it lasts. It may outlast a turn: what is proven is kept in memory as a trail (a few
// bytes a header), and whoever holds the end of a trail goes on from there.
//
// The engine's fork choice stays the only judge of a switch. A "yes" proves nothing, but one honest "no" is enough.
use std::{
    collections::HashMap,
    future::Future,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
        Mutex,
    },
    time::Duration,
};

use futures::{stream::FuturesUnordered, StreamExt};
use tari_common_types::types::FixedHash;
use tokio::time::{timeout, Instant};

use super::{
    synchronizer::{header_bytes, parent_hash_of, peer_fault_if_refusal},
    AgcSyncError,
    AgcSyncPeer,
    AgcSynchronizer,
    AgcTipClaim,
    SyncLanes,
    EXTENSION_CREDIT,
    HEADER_ASK_BATCH,
    HEADER_GATE_CHUNK,
    MAX_AGC_FIND_POINTS,
    MAX_AGC_SYNC_HEADERS,
};
use crate::chain_storage::chain_model_driver::{DrivenTip, HeaderTrail};

/// The most peers asked in one look.
pub const MAX_NEIGHBOURS_ASKED: usize = 24;

/// How long a peer may take for one answer: what the poll gives it for its tip. A peer slower than that is never synced from.
pub const LOOK_ANSWER_LIMIT: Duration = Duration::from_secs(10);

/// How long a look waits, in all, for the answers of ONE peer. Each batch of headers it proves adds [`LOOK_BATCH_WAIT`]. The time this node takes
/// to check them is not in it.
pub const LOOK_PROOF_WAIT: Duration = Duration::from_secs(15);
pub const LOOK_BATCH_WAIT: Duration = Duration::from_secs(1);

/// An answer that took longer than this, or did not come, is a slow one. After [`SLOW_ANSWERS`] of them in a row a peer gets only this long,
/// except in one look of [`FULL_HEARING`]. So one peer cannot slow a whole first sync, and a slow honest one is still heard in time.
pub const LOOK_SHORT_LIMIT: Duration = Duration::from_secs(1);
const SLOW_ANSWERS: u32 = 2;
const FULL_HEARING: u64 = 6;
const _: () = assert!((FULL_HEARING + 1) * EXTENSION_CREDIT < MAX_AGC_SYNC_HEADERS);

/// The blocks a look declares for the sync's ceiling, at its rate of a block every 5 s, so a sync is not cut for the time its node spent on asking
/// others: what the first questions may take, and then each batch of headers that is proven. (A light hash can take 0.3 s.)
pub const LOOK_DECLARES: u64 = 3;
const BATCH_DECLARES: u64 = 4;

/// How often the other peers are asked again while the node waits for one of them to answer.
const UNHEARD_RETRY: Duration = Duration::from_secs(5);

/// Two chains that part this close to the end of a stretch are left to the ordinary sync: tips differ by a few blocks all the time.
const SHALLOW: u64 = HEADER_ASK_BATCH;

/// The trails kept from one look to the next.
const MAX_TRAILS: usize = 8;

/// The other peers this node can ask, and what it makes of what they showed.
pub trait Neighbours: Send + Sync {
    /// The peers to ask, the ones this node chose first, without `but` (the peer it is syncing from).
    fn others(&self, but: Option<&[u8]>) -> Vec<Arc<dyn AgcSyncPeer>>;
    /// `peer` proved more work than all of the chain this node was following: it is the one to sync from next.
    fn proved_heavier(&self, peer: &[u8]);
    /// `peer` said it has another chain, and what it showed for it does not hold.
    fn misled(&self, peer: &[u8], why: &AgcSyncError);
}

/// What the synchronizer remembers from one look to the next. Lost at a restart, which costs the proofs again.
#[derive(Default)]
pub(super) struct LookMemory {
    looks: u64,
    /// The slow answers of a peer in a row.
    slow: HashMap<Vec<u8>, u32>,
    /// Newest last.
    trails: Vec<HeaderTrail>,
}

/// The chain a sync is about to follow: this node's own up to `own_top`, then `headers`, which sit on block `fork` and passed the gate.
/// (`fork` is below `own_top` once some of their blocks are applied.)
pub(super) struct Ahead<'a> {
    pub fork: u64,
    pub own_top: u64,
    pub headers: &'a [Vec<u8>],
    /// The peer that served them, and where its chain ends by its own word.
    pub peer: &'a dyn AgcSyncPeer,
    pub end: u64,
}

/// What a look came to.
pub(super) enum Look {
    /// Somebody answered, and no chain is known to be heavier.
    Heard,
    /// Nobody was there to ask, or nobody answered.
    Unheard,
    /// Another peer proved a heavier chain. It parts from the one ahead after this height.
    Outweighed(u64),
    /// The peer this node follows was caught in a broken proof.
    Broken(AgcSyncError),
}

/// The time a peer has left, and the most it gets for one answer.
struct Patience {
    left: Duration,
    each: Duration,
}

impl Patience {
    fn full() -> Self {
        Self { left: LOOK_PROOF_WAIT, each: LOOK_ANSWER_LIMIT }
    }

    async fn wait<T>(&mut self, answer: impl Future<Output = Result<T, AgcSyncError>>) -> Result<T, AgcSyncError> {
        let asked = Instant::now();
        let answer = timeout(self.left.min(self.each), answer).await;
        self.left = self.left.saturating_sub(asked.elapsed());
        answer.unwrap_or_else(|_| Err(AgcSyncError::Transport("no answer in time".into())))
    }
}

/// One side of a dispute.
struct Side<'a> {
    peer: &'a dyn AgcSyncPeer,
    trail: HeaderTrail,
    /// Where its chain ends, by its own word, which is asked for again there.
    end: u64,
    ended: bool,
    /// The headers this node already has: those of the chain ahead, up to this height.
    in_hand: u64,
    patience: Patience,
}

/// The peer this node follows, as a side of every dispute of one look.
enum Server<'a> {
    /// Nobody has disputed its chain yet.
    Unasked,
    Proving(Side<'a>),
    /// It cannot go on. The fault, if it was one.
    Out(HeaderTrail, Option<AgcSyncError>),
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

fn is_fault(e: &AgcSyncError) -> bool {
    matches!(e, AgcSyncError::PeerFault(_) | AgcSyncError::BadProofOfWork(_) | AgcSyncError::ClaimNotMet { .. })
}

impl AgcSynchronizer {
    /// [`look_around`](Self::look_around), and a wait when nobody has answered for so long that the next `taking` blocks could lead past the way
    /// back. The wait is bounded, and a node that has had it goes on: its one peer may be all there is.
    pub(super) async fn stop_and_look(&self, neighbours: &dyn Neighbours, ahead: &Ahead<'_>, to: u64, taking: u64, lanes: &SyncLanes) -> Look {
        loop {
            let look = self.look_around(neighbours, ahead, to, lanes).await;
            match look {
                Look::Heard => self.credit.heard(),
                Look::Unheard if self.credit.must_wait(taking) => {
                    let _paused = Paused::new(lanes);
                    lanes.declare(1);
                    tokio::time::sleep(UNHEARD_RETRY).await;
                    if self.credit.waited(UNHEARD_RETRY) {
                        log::warn!(
                            target: "agc::sync",
                            "no other peer has answered for {} blocks, and the node has waited for one: it goes on with the one peer it has, which it cannot compare with anybody",
                            self.credit.unheard()
                        );
                    }
                    continue;
                },
                _ => {},
            }
            return look;
        }
    }

    /// Look around before the blocks up to `to` are taken.
    async fn look_around(&self, neighbours: &dyn Neighbours, ahead: &Ahead<'_>, to: u64, lanes: &SyncLanes) -> Look {
        let others = neighbours.others(ahead.peer.origin().as_deref());
        if others.is_empty() {
            return Look::Unheard;
        }
        let _paused = Paused::new(lanes);
        lanes.declare(LOOK_DECLARES);
        let full_hearing = {
            let mut memory = self.look_memory();
            memory.looks += 1;
            let asked: Vec<Vec<u8>> = others.iter().filter_map(|p| p.origin()).collect();
            memory.slow.retain(|peer, _| asked.contains(peer));
            memory.looks % FULL_HEARING == 0
        };
        let server = tokio::sync::Mutex::new(Server::Unasked);
        let heard = AtomicBool::new(false);
        let (server_ref, heard_ref) = (&server, &heard);
        let mut asked = FuturesUnordered::new();
        for peer in others.iter().take(MAX_NEIGHBOURS_ASKED) {
            asked.push(async move {
                let peer = peer.as_ref();
                (peer.origin().unwrap_or_default(), self.ask(peer, ahead, to, full_hearing, server_ref, heard_ref, lanes).await)
            });
        }
        // No clock of its own ends this: each peer has its own, and only headers that hold add to it. The turn at the gate ends it at the latest.
        let mut parts_at = None;
        while let Some((peer, shown)) = asked.next().await {
            match shown {
                Ok(Some(height)) => {
                    parts_at = Some(height);
                    neighbours.proved_heavier(&peer);
                    break;
                },
                Ok(None) => {},
                Err(e) => {
                    log::debug!(target: "agc::sync", "a peer asked about the chain ahead showed nothing: {e}");
                    if is_fault(&e) {
                        neighbours.misled(&peer, &e);
                    }
                },
            }
        }
        drop(asked);
        if let Server::Out(_, Some(fault)) = server.into_inner() {
            return Look::Broken(fault);
        }
        match parts_at {
            Some(height) => {
                log::warn!(
                    target: "agc::sync",
                    "no block above {height} is taken from this peer: another peer's chain parts from its chain there and has more proven work than all of it"
                );
                Look::Outweighed(height)
            },
            None if heard.load(Ordering::SeqCst) => Look::Heard,
            None => Look::Unheard,
        }
    }

    fn look_memory(&self) -> std::sync::MutexGuard<'_, LookMemory> {
        self.looked.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// What one peer shows against the chain ahead: `Some(height)` where its heavier chain parts from it, `None` for nothing better.
    #[allow(clippy::too_many_arguments)]
    async fn ask<'a>(
        &self,
        peer: &'a dyn AgcSyncPeer,
        ahead: &Ahead<'a>,
        to: u64,
        full_hearing: bool,
        server: &tokio::sync::Mutex<Server<'a>>,
        heard: &AtomicBool,
        lanes: &SyncLanes,
    ) -> Result<Option<u64>, AgcSyncError> {
        let origin = peer.origin().unwrap_or_default();
        let slow = self.look_memory().slow.get(&origin).copied().unwrap_or(0);
        let mut patience = Patience::full();
        if slow >= SLOW_ANSWERS && !full_hearing {
            patience = Patience { left: LOOK_SHORT_LIMIT * 3, each: LOOK_SHORT_LIMIT };
        }
        let to = to.min(ahead.last_known());
        let near = to.saturating_sub(SHALLOW);
        let heights = if near == to { vec![to] } else { vec![to, near] };
        let asked = Instant::now();
        let held = self.held_by(peer, ahead, &heights, &mut patience).await;
        let in_time = held.is_ok() && asked.elapsed() <= LOOK_SHORT_LIMIT;
        self.look_memory().slow.insert(origin, if in_time { 0 } else { slow.saturating_add(1) });
        let held = held?;
        heard.store(true, Ordering::SeqCst);
        if held.is_some() {
            return Ok(None);
        }
        let Some(claim) = patience.wait(peer.tip_claim()).await? else { return Ok(None) };
        let Some(own) = self.drive(|d| d.tip()).await? else { return Ok(None) };
        let disputed = self.dispute(peer, &claim, ahead, near, own, patience, server, lanes).await;
        match disputed {
            // Headers are judged against this node's chain, and the peer has one that moves too: neither is a lie.
            Err(e) if is_fault(&e) && !matches!(e, AgcSyncError::BadProofOfWork(_)) => {
                let moved = self.drive(|d| d.tip()).await? != Some(own) ||
                    timeout(LOOK_ANSWER_LIMIT, peer.tip_claim()).await.is_ok_and(|c| c.is_ok_and(|c| c.is_none_or(|c| c.hash != claim.hash)));
                if moved {
                    Ok(None)
                } else {
                    Err(e)
                }
            },
            other => other,
        }
    }

    /// The dispute between `peer` and the peer this node follows, to its end (see the top of this file).
    #[allow(clippy::too_many_arguments)]
    async fn dispute<'a>(
        &self,
        peer: &'a dyn AgcSyncPeer,
        claim: &AgcTipClaim,
        ahead: &Ahead<'a>,
        near: u64,
        own: DrivenTip,
        mut patience: Patience,
        server: &tokio::sync::Mutex<Server<'a>>,
        lanes: &SyncLanes,
    ) -> Result<Option<u64>, AgcSyncError> {
        let Some(mut server_work) = self.server_work(server, ahead).await? else { return Ok(None) };
        // It does not even claim more than was proven against it.
        if claim.work.is_none_or(|w| w <= server_work) {
            return Ok(None);
        }
        let Some(parts_at) = self.parts_at(peer, ahead, near, &mut patience).await? else { return Ok(None) };
        if parts_at >= claim.height {
            // It is on the same chain, and behind.
            return Ok(None);
        }
        // The chain ahead may be a branch off this node's own, and the peer on this node's own: its trail begins at the last block it shares with
        // this node, which need not be proven again.
        let base = if parts_at == ahead.own_top && own.height > ahead.own_top {
            let mine = Ahead { fork: own.height, own_top: own.height, headers: &[], ..*ahead };
            self.parts_at(peer, &mine, own.height + 1, &mut patience).await?.unwrap_or(parts_at)
        } else {
            parts_at.min(ahead.own_top)
        };
        if own.height - base > MAX_AGC_SYNC_HEADERS {
            // This node cannot go back that far, whoever is right. The ordinary sync raises the alarm for it.
            return Ok(None);
        }
        let Some(trail) = self.trail_for(peer, base, &mut patience).await? else { return Ok(None) };
        // It said it does not hold this block. If it serves it all the same, the two chains part elsewhere or nowhere.
        if parts_at >= base && trail.tip.height <= parts_at {
            let theirs = patience.wait(peer.headers(parts_at + 1, 1)).await?.into_iter().next().map(header_bytes).transpose()?;
            let followed = match ahead.header_above(parts_at) {
                Some(header) => Some(header.clone()),
                None => self.drive(move |d| d.header_bytes_at(parts_at + 1)).await?.map(|(header, _)| header),
            };
            if theirs.is_some() && theirs == followed {
                return Err(AgcSyncError::PeerFault(format!("it said it does not hold block {} and served its header", parts_at + 1)));
            }
        }
        let mut rival = Side { peer, trail, end: claim.height, ended: false, in_hand: parts_at, patience };
        loop {
            if rival.trail.work > server_work {
                // The peer this node follows must go on. All disputes of this look share what it proves.
                let mut server = server.lock().await;
                let Server::Proving(side) = &mut *server else { return Ok(Some(parts_at)) };
                if side.trail.work < rival.trail.work {
                    let went_on = self.go_on(side, ahead, lanes).await;
                    if side.ended || went_on.is_err() {
                        *server = Server::Out(side.trail.clone(), went_on.err().filter(is_fault));
                        return Ok(Some(parts_at));
                    }
                }
                server_work = side.trail.work;
            } else if rival.ended {
                return Ok(None);
            } else {
                self.go_on(&mut rival, ahead, lanes).await?;
            }
        }
    }

    /// The work the peer this node follows has proven. `None` when the driver weighs nothing: then nothing can be compared.
    async fn server_work<'a>(&self, server: &tokio::sync::Mutex<Server<'a>>, ahead: &Ahead<'a>) -> Result<Option<u128>, AgcSyncError> {
        let mut server = server.lock().await;
        if let Server::Unasked = *server {
            let trail = match self.trail_for(ahead.peer, ahead.own_top, &mut Patience::full()).await {
                // It did not say where it is. It may yet prove its chain from here.
                Err(AgcSyncError::Transport(_)) => self.trail_at(ahead.own_top).await?,
                trail => trail?,
            };
            let Some(trail) = trail else { return Ok(None) };
            *server = Server::Proving(Side::following(ahead, trail));
        }
        Ok(match &*server {
            Server::Unasked => None,
            Server::Proving(side) => Some(side.trail.work),
            Server::Out(trail, _) => Some(trail.work),
        })
    }

    async fn trail_at(&self, height: u64) -> Result<Option<HeaderTrail>, AgcSyncError> {
        let (hash, work) = self.drive(move |d| Ok((d.hash_at(height)?, d.work_at(height)?))).await?;
        Ok(hash.zip(work).map(|(hash, work)| HeaderTrail::at(DrivenTip { height, hash }, work)))
    }

    /// The trail `peer` goes on from: the longest one kept whose end it holds, or the block at `base`, which both hold.
    async fn trail_for(&self, peer: &dyn AgcSyncPeer, base: u64, patience: &mut Patience) -> Result<Option<HeaderTrail>, AgcSyncError> {
        let mut kept = self.look_memory().trails.clone();
        kept.retain(|t| t.tip.height > base);
        kept.sort_by(|a, b| b.tip.height.cmp(&a.tip.height));
        // One question for each height, as the points of one message must fall.
        while !kept.is_empty() {
            let mut points: Vec<(u64, FixedHash)> = kept.iter().map(|t| (t.tip.height, t.tip.hash)).collect();
            points.dedup_by_key(|(height, _)| *height);
            let held = patience.wait(peer.find_split(points.clone())).await?;
            if let Some(hash) = held.and_then(|h| points.iter().find(|(height, _)| *height == h)).map(|(_, hash)| *hash) {
                if let Some(trail) = kept.iter().find(|t| t.tip.hash == hash) {
                    let fork = trail.fork;
                    // Judged against this node's chain up to its fork, so it is worth nothing if that block went.
                    if self.drive(move |d| d.hash_at(fork.height)).await? == Some(fork.hash) {
                        return Ok(Some(trail.clone()));
                    }
                }
            }
            kept.retain(|t| !points.contains(&(t.tip.height, t.tip.hash)));
        }
        self.trail_at(base).await
    }

    fn keep_trail(&self, before: FixedHash, trail: &HeaderTrail) {
        let mut memory = self.look_memory();
        let trails = &mut memory.trails;
        trails.retain(|t| t.tip.hash != before && t.tip.hash != trail.tip.hash);
        if trails.len() >= MAX_TRAILS {
            trails.remove(0);
        }
        trails.push(trail.clone());
    }

    /// One more batch of `side`'s headers through the engine's checks, or the finding that its chain has ended.
    async fn go_on(&self, side: &mut Side<'_>, ahead: &Ahead<'_>, lanes: &SyncLanes) -> Result<(), AgcSyncError> {
        let at = side.trail.tip;
        if at.height >= side.end {
            // A chain grows while it is proven, so its end is asked for again when it is reached.
            let claim = side.patience.wait(side.peer.tip_claim()).await?;
            let Some(claim) = claim.filter(|c| c.height > at.height) else {
                side.ended = true;
                let claimed = claim.filter(|c| c.hash == at.hash).and_then(|c| c.work);
                return match claimed {
                    Some(claimed) if claimed > side.trail.work => Err(AgcSyncError::ClaimNotMet { claimed, delivered: side.trail.work }),
                    _ => Ok(()),
                };
            };
            side.end = claim.height;
        }
        let next = at.height + 1;
        let last = side.end.min(at.height + HEADER_ASK_BATCH);
        let in_hand = ahead.between(at.height, last.min(side.in_hand));
        let batch: Vec<Vec<u8>> = if in_hand.is_empty() {
            let count = last - at.height;
            let served = side.patience.wait(side.peer.headers(next, count)).await?;
            if served.is_empty() || served.len() as u64 > count {
                return Err(AgcSyncError::PeerFault(format!("asked for {count} headers from {next}, got {}", served.len())));
            }
            served.into_iter().map(header_bytes).collect::<Result<_, _>>()?
        } else {
            in_hand.to_vec()
        };
        for chunk in batch.chunks(HEADER_GATE_CHUNK as usize) {
            let (trail, headers, origin) = (side.trail.clone(), chunk.to_vec(), side.peer.origin());
            // The side lets go of what the engine is about to add to, or it would be copied each time.
            side.trail.context = Arc::new(());
            let Some((trail, refused)) = self.drive(move |d| d.extend_trail(trail, headers, origin)).await? else {
                return Err(AgcSyncError::Task("this engine follows no trail".into()));
            };
            side.trail = trail;
            if let Some(e) = refused {
                return Err(peer_fault_if_refusal(e));
            }
        }
        self.keep_trail(at.hash, &side.trail);
        side.patience.left += LOOK_BATCH_WAIT;
        lanes.declare(BATCH_DECLARES);
        Ok(())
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

    async fn hash_ahead(&self, ahead: &Ahead<'_>, height: u64) -> Result<Option<FixedHash>, AgcSyncError> {
        if height <= ahead.own_top {
            return self.drive(move |d| d.hash_at(height)).await;
        }
        Ok(ahead.header_above(height).and_then(|h| parent_hash_of(h)))
    }
}

impl<'a> Side<'a> {
    /// The peer this node follows. Most of what it must prove first is in hand.
    fn following(ahead: &Ahead<'a>, trail: HeaderTrail) -> Self {
        let in_hand = ahead.fork + ahead.headers.len() as u64;
        Self { peer: ahead.peer, trail, end: ahead.end, ended: false, in_hand, patience: Patience::full() }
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
