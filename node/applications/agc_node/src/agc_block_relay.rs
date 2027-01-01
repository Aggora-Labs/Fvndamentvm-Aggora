// Copyright 2026. The AggoraCoin Project
//
// Story 9.10 (D-136, D-139): **the send side of the block push.** The host publishes every block it APPLIED as its tip on a small bounded
// queue (`ChainModelDriver::block_relay_queue`: a miner's submit, a peer's push and a sync alike); this task takes them off and offers
// each to every connected peer except the one it came from, as method 8 of `t/agcsync/1` (`push_agc_block`). The receiver judges it with
// the same handler a sync's blocks meet; the poll (`agc_peer_sync.rs`) stays as the fallback that heals a missed push.
//
// - **Never in the poll loop.** Every (block, peer) send is its OWN task with its own `SEND_DEADLINE`; the dispatcher never awaits one.
// - **I-10 (D-26).** Bounded: the queue holds `BLOCK_QUEUE_CAP` blocks and drops the oldest; at most `MAX_CONCURRENT_SENDS` sends are in
//   flight (a permit before the spawn; with none free the send is skipped and the poll takes it); the sent ledger is bounded per peer and
//   in peers. A block is shared (`Arc`), not copied per peer. Nothing a peer chooses grows any of them.
// - **Only the tip.** A block that is no longer this node's tip when its turn comes is not pushed: a peer that is behind by more than one
//   block syncs.
// - **Not a catch-up's blocks.** A sync applies its blocks one by one, and each may still be the tip at its turn; pushing them all would be
//   the node's cost, and its network's push allowance at every receiver, with no use behind it. A block a running sync has more behind
//   (`agc_sync::CatchUp`) is held back: the next one replaces it, and it is pushed only if the sync ends or is cut on it, or if no next one
//   comes within `HELD_AT_MOST` (so a peer that stalls a sync keeps this node silent about a block for that long at most). A block a peer
//   pushed, or one that is not the sync's (a miner's own), is never held.
// - ⭐ **Compact first (Story 4.7, DW-517).** A block goes to a peer as an ANNOUNCEMENT, method 9 (`push_agc_compact_block`): the header, the nonce, an 8-byte
//   salted short id per payment, Mechanism 3's items. The receiver rebuilds from its own pool; if it lacks payments it names them and this task sends a
//   second call with exactly those. The block is decoded ONCE per block (`PreparedPush`), never per peer. A peer that answers `not_implemented` or
//   `unsupported_method` (an older node), or cannot rebuild, gets method 8 (the full block) as before. Bytes and round trips: the first call is the
//   announcement (8 B a payment); a peer that holds every payment is done in one call and no payment byte crosses; a peer that lacks k payments takes
//   one more call carrying those k payments and the announcement again (one extra round trip, and k payments instead of the whole block).
// - **Once per block hash per peer** (`SentLedger`), and never back to the peer the block came from. A send that was skipped (no permit),
//   failed (an RPC error or a timeout) or was answered "needs sync" is forgotten, so a transient fault does not suppress a later push.
// - **Story 20.12a (D-834): one peer holds at most `MAX_IN_FLIGHT_PER_PEER` of the permits** (the item relay's cap, `agc_relay::PeerSends`), and a
//   push answered "needs sync" is **sent again** (`retry_needs_sync`): the receiver says it too when its push slots are held, and then the
//   block is wanted a moment later.
use std::{sync::Arc, time::Duration};

use log::*;

use crate::{
    agc_relay::{PeerSends, MAX_ATTEMPTS, MAX_IN_FLIGHT_PER_PEER, RETRY_DELAY},
    drop_counters::{self, DropReason},
};
use futures::future::BoxFuture;
use tari_comms::{CommsNode, peer_manager::NodeId, protocol::rpc::{RpcError, RpcStatusCode}};
use tari_core::{
    agc_service::{new_relay_secret, BlockRelayQueue, PreparedPush, RelayBlock, SentLedger},
    base_node::sync::agc_sync::{AgcSyncClient, CatchUp},
    chain_storage::chain_model_driver::ChainModelDriver,
    agc_service::item_relay::PUSH_NEEDS_SYNC,
    proto::base_node::{AgcPushBlockRequest, AgcPushCompactRequest},
};
use tari_shutdown::ShutdownSignal;
use tari_utilities::ByteArray;
use tokio::{sync::Semaphore, time};

const LOG_TARGET: &str = "agc::block_relay";

/// The longest one push to one peer may take, connect included. Far under `agc_peer_sync::SYNC_TIMEOUT` (60 s), and the same as its
/// `TIP_TIMEOUT` (10 s).
pub const SEND_DEADLINE: Duration = Duration::from_secs(10);

/// The longest the dispatcher waits for its own tip, so a busy engine cannot stall every later block.
const TIP_TIMEOUT: Duration = Duration::from_secs(10);

/// The most pushes in flight at once, across all peers and blocks.
pub const MAX_CONCURRENT_SENDS: usize = 16;

/// The longest a held block waits for its sync's next one before it is pushed all the same. Far above the time between two blocks of a
/// catch-up that is going well, and short beside the block time.
pub const HELD_AT_MOST: Duration = Duration::from_secs(10);

/// Start the block relay task. It does nothing if the driver relays no blocks. It ends when `shutdown` fires.
pub fn spawn(
    driver: Arc<dyn ChainModelDriver>,
    comms: CommsNode,
    shutdown: ShutdownSignal,
    network: tari_common::configuration::Network,
    catch_up: Arc<CatchUp>,
) -> Option<tokio::task::JoinHandle<()>> {
    let queue = driver.block_relay_queue()?;
    Some(tokio::spawn(run(driver, queue, comms, shutdown, network, catch_up)))
}

async fn run(
    driver: Arc<dyn ChainModelDriver>,
    queue: Arc<BlockRelayQueue>,
    comms: CommsNode,
    mut shutdown: ShutdownSignal,
    network: tari_common::configuration::Network,
    catch_up: Arc<CatchUp>,
) {
    // Story 4.7: this node's secret for the nonces it announces blocks under (random per process).
    let secret = new_relay_secret();
    info!(target: LOG_TARGET, "AGC block push started: each new tip goes to each connected peer once; of a sync's catch-up, what it ends on");
    let mut connectivity = comms.connectivity();
    let mut ledger = SentLedger::new();
    let permits = Arc::new(Semaphore::new(MAX_CONCURRENT_SENDS));
    let peer_sends = PeerSends::default();
    let (failed_tx, mut failed_rx) = tokio::sync::mpsc::unbounded_channel::<(NodeId, [u8; 32])>();
    let mut reported_drops = 0u64;
    let mut held = None;
    loop {
        // Sends that failed or were answered "needs sync" are taken back out of the ledger before the next block is dispatched.
        while let Ok((peer, hash)) = failed_rx.try_recv() {
            ledger.forget(peer.as_bytes(), &hash);
        }
        let block = tokio::select! {
            _ = &mut shutdown => break,
            block = next_turn(&queue, &catch_up, &mut held) => block,
        };
        while let Ok((peer, hash)) = failed_rx.try_recv() {
            ledger.forget(peer.as_bytes(), &hash);
        }
        // Story 16.30: a block the queue dropped (it drops its oldest when full) is counted; the poll still takes the peers that lack it.
        drop_counters::note_queue_drops(DropReason::BlockRelayQueueFull, queue.dropped(), &mut reported_drops);
        if !still_the_tip(&driver, &block).await {
            continue;
        }
        let Some(connections) =
            drop_counters::list_or_drop(connectivity.get_active_connections().await, DropReason::BlockRelayNoConnectionList, "a new block goes unpushed")
        else {
            continue;
        };
        // Story 4.7: the block, decoded once and announced once, shared by every send below. `None` (it would not announce): every send is method 8.
        let prepared: Option<Arc<PreparedPush>> = {
            let bytes = block.bytes.clone();
            match tokio::task::spawn_blocking(move || PreparedPush::new(&bytes, network, secret)).await {
                Ok(Ok(p)) => Some(Arc::new(p)),
                Ok(Err(e)) => {
                    debug!(target: LOG_TARGET, "block {} is not announced compactly ({e}); it goes whole", block.height);
                    None
                },
                Err(e) => {
                    warn!(target: LOG_TARGET, "block {}: the announcement task failed: {e}", block.height);
                    None
                },
            }
        };
        let conns: Vec<(NodeId, tari_comms::connection_manager::PeerConnection)> =
            connections.into_iter().map(|c| (c.peer_node_id().clone(), c)).collect();
        dispatch_block(&block, conns, &mut ledger, &permits, &peer_sends, &failed_tx, |conn, peer, block| {
            send_one(conn, peer, block, prepared.clone())
        });
    }
    info!(target: LOG_TARGET, "AGC block push stopped");
}

/// A held block and the time by which it is pushed all the same.
pub(crate) type Held = Option<(RelayBlock, time::Instant)>;

/// The next block to look at: the queue's next, or the held one when its sync has ended or has brought nothing after it for `HELD_AT_MOST`.
/// Cancelling it loses nothing: a held block stays in `held`.
pub(crate) async fn next_turn(queue: &BlockRelayQueue, catch_up: &CatchUp, held: &mut Held) -> RelayBlock {
    loop {
        let now = time::Instant::now();
        if let Some((block, _)) = held.take_if(|(block, until)| now >= *until || !catch_up.has_more_behind(&block.bytes)) {
            return block;
        }
        let until = held.as_ref().map(|(_, until)| *until);
        tokio::select! {
            // A newer block first: it makes the held one old.
            biased;
            block = queue.pop() => {
                *held = None;
                if block.from_peer.is_some() || !catch_up.has_more_behind(&block.bytes) {
                    return block;
                }
                drop_counters::note(DropReason::BlockRelayCatchingUp, format!("block {}: the sync has more behind it", block.height));
                *held = Some((block, time::Instant::now() + HELD_AT_MOST));
            },
            _ = catch_up.ended() => {},
            _ = time::sleep_until(until.unwrap_or(now)), if until.is_some() => {},
        }
    }
}

/// Only the tip is pushed (see above). The read is a driver call, so it runs off the async executor.
pub(crate) async fn still_the_tip(driver: &Arc<dyn ChainModelDriver>, block: &RelayBlock) -> bool {
    let d = driver.clone();
    let tip = time::timeout(TIP_TIMEOUT, tokio::task::spawn_blocking(move || d.tip())).await;
    let tip = tip.map_err(|_| format!("the tip read took over {TIP_TIMEOUT:?}"));
    tip_allows_push(tip, block)
}

/// ⭐ **Story 16.30: the decision "is this block still the tip, and could the tip be read?", taken out of `run`'s loop so a test can drive each answer.**
/// `true`: push it. `false`: it is not pushed, and the reason is counted: no longer the tip is a SUPERSESSION (the poll takes the peers that lack it), a tip
/// that could not be read (an error, a failed task, a timeout) is a DROP, warned.
fn tip_allows_push<E1: std::fmt::Display, E2: std::fmt::Display, E3: std::fmt::Display>(
    tip: Result<Result<Result<Option<tari_core::chain_storage::chain_model_driver::DrivenTip>, E1>, E2>, E3>,
    block: &RelayBlock,
) -> bool {
    match tip {
        Ok(Ok(Ok(Some(t)))) if t.hash.as_slice() == block.hash.as_slice() => true,
        Ok(Ok(Ok(_))) => {
            drop_counters::note(DropReason::BlockRelaySuperseded, format!("block {} is no longer the tip; it is not pushed (the poll takes the peers that lack it)", block.height));
            false
        },
        Ok(Ok(Err(e))) => {
            drop_counters::note(DropReason::BlockRelayTipUnreadable, format!("block {} was not pushed: the tip could not be read: {e}", block.height));
            false
        },
        Ok(Err(e)) => {
            drop_counters::note(DropReason::BlockRelayTipUnreadable, format!("block {} was not pushed: the tip read task failed: {e}", block.height));
            false
        },
        Err(e) => {
            drop_counters::note(DropReason::BlockRelayTipUnreadable, format!("block {} was not pushed: {e}", block.height));
            false
        },
    }
}

/// ⭐ **Story 16.36 (B4): the dispatch of one block to the connected peers, the body of `run`'s send loop taken out unchanged so a test can give it a
/// send function (as `agc_relay::Dispatcher` takes one).** For each peer except the one the block came from: the peer's own cap and the permit FIRST (a send skipped for want of
/// one stays unrecorded, or it would never be retried), then the ledger's once-per-block-per-peer mark, then the send in its own task holding the permit;
/// a send that returns `false` is forgotten by the ledger (through `failed_tx`). The dispatcher never awaits a send.
pub(crate) fn dispatch_block<C, F, Fut>(
    block: &RelayBlock,
    peers: Vec<(NodeId, C)>,
    ledger: &mut SentLedger,
    permits: &Arc<Semaphore>,
    peer_sends: &PeerSends,
    failed_tx: &tokio::sync::mpsc::UnboundedSender<(NodeId, [u8; 32])>,
    send: F,
) where
    C: Send + 'static,
    F: Fn(C, NodeId, RelayBlock) -> Fut,
    Fut: std::future::Future<Output = bool> + Send + 'static,
{
    for (peer, conn) in peers {
        if block.from_peer.as_deref() == Some(peer.as_bytes()) {
            continue;
        }
        // Story 20.12a: the peer's own cap, before a node-wide permit, so a peer at its cap never makes another peer skip.
        let Some(peer_slot) = peer_sends.try_take(peer.as_bytes()) else {
            drop_counters::note(DropReason::BlockRelayNoPermit, format!("peer {peer}: it holds its {MAX_IN_FLIGHT_PER_PEER} pushes in flight; this one is skipped (the poll recovers it)"));
            continue;
        };
        // The permit first: a send that is skipped for want of one must stay unrecorded, or it would never be retried.
        let Ok(permit) = permits.clone().try_acquire_owned() else {
            // Story 16.30: counted and warned (rate-limited). No retry: the receiver's poll takes the block.
            drop_counters::note(DropReason::BlockRelayNoPermit, format!("peer {peer}: {MAX_CONCURRENT_SENDS} pushes in flight; this one is skipped (the poll recovers it)"));
            continue;
        };
        if !ledger.first_send(peer.as_bytes(), block.hash) {
            continue;
        }
        let block = block.clone();
        let failed = failed_tx.clone();
        let sending = send(conn, peer.clone(), block.clone());
        tokio::spawn(async move {
            let (_permit, peer_slot) = (permit, peer_slot);
            let sent = sending.await;
            // Freed before a failure is reported, so the next dispatch to this peer can take it.
            drop(peer_slot);
            if !sent {
                let _ = failed.send((peer, block.hash));
            }
        });
    }
}

/// **Story 16.25 (DW-879):** does a push of a block of `block_len` canonical bytes fit one RPC frame? (`AgcPushBlockRequest { block }` is the block's bytes
/// under a one-byte tag and a length varint.) Never a consensus rule: a block that does not fit is simply not pushed.
pub(crate) fn push_fits_one_frame(block_len: usize) -> bool {
    // a protobuf varint takes one byte per started 7 bits of the value
    let varint_bytes = ((usize::BITS - (block_len | 1).leading_zeros()) as usize).div_ceil(7);
    1 + varint_bytes + block_len <= tari_comms::protocol::rpc::RPC_MAX_FRAME_SIZE
}

/// ⭐ **Story 16.30:** `true` (counted as a DEFERRAL, `block_relay.over_frame`) when the block cannot be pushed whole because its request is more than one RPC frame: the receiver's
/// poll syncs it (through `t/agcsync/2` if it does not fit one message), so nothing is lost.
fn over_frame(peer: &NodeId, block: &RelayBlock) -> bool {
    if push_fits_one_frame(block.bytes.len()) {
        return false;
    }
    drop_counters::note(
        DropReason::BlockRelayOverFrame,
        format!("peer {peer}: block {} is {} bytes, more than one RPC frame: not pushed; the poll's sync carries it", block.height, block.bytes.len()),
    );
    true
}

/// The most bytes a compact push's SECOND call may take: one RPC frame (its request is the announcement and the payments the peer lacked).
const COMPACT_SECOND_CALL_MAX: usize = tari_comms::protocol::rpc::RPC_MAX_FRAME_SIZE;

/// **Story 4.7:** is this RPC failure the answer of a node that does not serve method 9 (an older one)? Then the block goes whole by method 8.
fn method_not_served(e: &RpcError) -> bool {
    matches!(e, RpcError::RequestFailed(s) if matches!(s.as_status_code(), RpcStatusCode::NotImplemented | RpcStatusCode::UnsupportedMethod))
}

/// What one peer's push came to.
enum Sent {
    /// The peer gave a verdict (`outcome`, `reason`) or needs a sync (the ledger forgets that).
    Answered(u32, String),
    /// The compact method is not available or could not finish; send the full block.
    GoWhole,
    /// The send failed.
    Failed(String),
}

/// `true` if the peer took a verdict on the block; `false` if the push failed or the peer said it needs a sync (the ledger forgets it).
async fn send_one(conn: tari_comms::connection_manager::PeerConnection, peer: NodeId, block: RelayBlock, prepared: Option<Arc<PreparedPush>>) -> bool {
    let started = time::Instant::now();
    let mut conn = conn;
    // Story 16.25 (DW-879, the cheap half), kept: a block that cannot be announced AND cannot fit one frame cannot be sent at all: no connection is made and no
    // failure is logged. `true` keeps the ledger's record, so it is not retried either: the receiver's poll syncs the block, through `t/agcsync/2` if it does not fit one message.
    if prepared.is_none() && over_frame(&peer, &block) {
        return true;
    }
    // Read before the outer timeout starts, so a retry stops at its own deadline and the peer's answer is kept.
    let deadline = started + SEND_DEADLINE;
    let round = async {
        let builder = AgcSyncClient::builder().with_deadline(SEND_DEADLINE).with_deadline_grace_period(Duration::from_secs(2));
        let client = conn.connect_rpc_using_builder(builder).await.map_err(|e| e.to_string())?;
        let mut push = Push { client, prepared, peer: peer.clone(), block: block.clone() };
        // Story 20.12a: all the attempts share the one `SEND_DEADLINE`, so a permit is held no longer than before.
        retry_needs_sync(&mut push, deadline, |p| Box::pin(push_once(p))).await
    };
    settle_round(&peer, &block, time::timeout(SEND_DEADLINE, round).await.ok(), started)
}

/// What one push to one peer needs, held across its attempts.
struct Push {
    client: AgcSyncClient,
    prepared: Option<Arc<PreparedPush>>,
    peer: NodeId,
    block: RelayBlock,
}

/// One attempt: `(outcome, reason)` as the peer answered, or why the call failed.
async fn push_once(push: &mut Push) -> Result<(u32, String), String> {
    // ⭐ Compact first.
    if let Some(prepared) = &push.prepared {
        match send_compact(&mut push.client, prepared).await {
            Sent::Answered(outcome, reason) => return Ok((outcome, reason)),
            Sent::Failed(e) => return Err(e),
            Sent::GoWhole => {},
        }
    }
    // Story 16.25 (DW-879, the cheap half): a push whose request cannot fit one RPC frame cannot be sent. It is not attempted (no failure line);
    // `Ok(PUSH_ALREADY_KNOWN)` keeps the ledger's record, so it is not retried either: the receiver's poll syncs the block, through `t/agcsync/2` if
    // it does not fit one message.
    if over_frame(&push.peer, &push.block) {
        return Ok((tari_core::agc_service::item_relay::PUSH_ALREADY_KNOWN, String::new()));
    }
    push.client
        .push_agc_block(AgcPushBlockRequest { block: push.block.bytes.as_ref().clone() })
        .await
        .map(|r| (r.outcome, r.reason))
        .map_err(|e| e.to_string())
}

/// ⭐ **Story 20.12a (D-834): an honest pusher told "needs sync" tries again.** The receiver answers it when its push slots are held (or the
/// sender's range is over its window), when it is behind, or when it will not judge the block yet; the first passes in a moment. At most
/// [`MAX_ATTEMPTS`] attempts, [`RETRY_DELAY`] apart (the item relay's bounds), none past `deadline`; any other answer, and a failed call, ends it at once.
async fn retry_needs_sync<C>(
    ctx: &mut C,
    deadline: time::Instant,
    mut attempt: impl for<'a> FnMut(&'a mut C) -> BoxFuture<'a, Result<(u32, String), String>>,
) -> Result<(u32, String), String> {
    let mut answer = attempt(ctx).await;
    let mut attempts = 1;
    while attempts < MAX_ATTEMPTS && matches!(&answer, Ok((outcome, _)) if *outcome == PUSH_NEEDS_SYNC) {
        attempts += 1;
        let again = async {
            time::sleep(RETRY_DELAY).await;
            attempt(ctx).await
        };
        // A retry the deadline cuts off leaves the last answer standing: the peer did answer, so this is no send failure.
        match time::timeout_at(deadline, again).await {
            Ok(next) => answer = next,
            Err(_) => break,
        }
    }
    answer
}

/// ⭐ **Story 16.30: what one push came to, taken out of `send_one` so a test can drive each answer.** `None` is a timeout. A push that timed out or failed is
/// a counted DROP (`block_relay.send_failed`, warned; the ledger forgets it and the receiver's poll takes the block); an answered push is the peer's decision.
fn settle_round(peer: &NodeId, block: &RelayBlock, round: Option<Result<(u32, String), String>>, started: time::Instant) -> bool {
    match round {
        None => {
            drop_counters::note(DropReason::BlockRelaySendFailed, format!("peer {peer}: the push of block {} timed out after {SEND_DEADLINE:?}", block.height));
            false
        },
        Some(Err(e)) => {
            drop_counters::note(DropReason::BlockRelaySendFailed, format!("peer {peer}: the push of block {} failed: {e}", block.height));
            false
        },
        Some(Ok((outcome, reason))) => {
            debug!(
                target: LOG_TARGET,
                "peer {peer}: block {} outcome {} {} in {:?}",
                block.height,
                outcome,
                reason,
                started.elapsed()
            );
            outcome != PUSH_NEEDS_SYNC
        },
    }
}

/// ⭐ **Story 4.7: method 9, in at most two calls.** The announcement; if the peer names payments it lacks, the announcement again with exactly those. A
/// peer without the method, or one that still cannot rebuild, or a second call that would not fit a frame, is [`Sent::GoWhole`].
async fn send_compact(client: &mut AgcSyncClient, prepared: &PreparedPush) -> Sent {
    use tari_core::agc_service::item_relay::PUSH_NEEDS_PAYMENTS;
    let first = match client
        .push_agc_compact_block(AgcPushCompactRequest { announcement: prepared.announcement().to_vec(), payments: Vec::new() })
        .await
    {
        Ok(r) => r,
        Err(e) if method_not_served(&e) => return Sent::GoWhole,
        Err(e) => return Sent::Failed(e.to_string()),
    };
    if first.outcome != PUSH_NEEDS_PAYMENTS {
        return Sent::Answered(first.outcome, first.reason);
    }
    // The peer lacks payments: send exactly those, if they are the block's and fit one frame.
    let Some(payments) = prepared.payments_for(&first.missing) else { return Sent::GoWhole };
    let size = prepared.announcement().len() + payments.iter().map(|p| p.len() + 4).sum::<usize>();
    if size > COMPACT_SECOND_CALL_MAX - 64 {
        return Sent::GoWhole;
    }
    match client
        .push_agc_compact_block(AgcPushCompactRequest { announcement: prepared.announcement().to_vec(), payments })
        .await
    {
        // Still short of something: it needs a sync (the poll takes the block, in full if it must).
        Ok(r) if r.outcome == PUSH_NEEDS_PAYMENTS => Sent::Answered(PUSH_NEEDS_SYNC, r.reason),
        Ok(r) => Sent::Answered(r.outcome, r.reason),
        Err(e) if method_not_served(&e) => Sent::GoWhole,
        Err(e) => Sent::Failed(e.to_string()),
    }
}

#[cfg(test)]
mod story_16_25_tests {
    use super::*;

    /// Story 16.25 (DW-879, the cheap half): the edge of one frame, measured against the real request message.
    #[test]
    fn a_push_is_attempted_only_if_its_request_fits_one_frame() {
        use prost::Message as _;
        let frame = tari_comms::protocol::rpc::RPC_MAX_FRAME_SIZE;
        assert!(push_fits_one_frame(1));
        assert!(push_fits_one_frame(frame - 8), "a block a few bytes under the frame fits with its tag and length");
        assert!(!push_fits_one_frame(frame));
        assert!(!push_fits_one_frame(frame + 1));
        // the helper agrees with the real message around the edge: it says "fits" exactly when the encoded request does
        for n in (frame - 10)..(frame + 2) {
            let real = AgcPushBlockRequest { block: vec![0u8; n] }.encoded_len() <= frame;
            assert_eq!(push_fits_one_frame(n), real, "a block of {n} B");
        }
    }

    /// ⭐ **Story 4.8 (D-826 §1 (i)): the push gate reads the REAL frame, whatever the LocalNet small-sync-message limit says.** A 1.74 MB block (2,315
    /// payments of 751 B) is above the scaled "one message" of 1 MiB, so the SYNC would take it in pieces, yet it is still pushed whole to a warm peer:
    /// warm relay is unchanged. Holds in both builds (the feature moves only `AgcSyncRpcService::one_message_limit`), and the gate's source names no
    /// scaled limit.
    #[test]
    fn story_4_8_small_sync_the_push_gate_reads_the_real_frame_whatever_the_scaled_limit() {
        use tari_core::base_node::sync::agc_sync::{small_sync_limits_for, BLOCK_PIECE_BYTES};
        let (scaled, piece) = small_sync_limits_for(true, Some("1048576"), None).expect("feature + env arm it");
        assert_eq!((scaled, piece), (1_048_576, BLOCK_PIECE_BYTES));
        let l6_block = 2_315 * tari_core::validation::payment::PAIR_WIRE_LEN + 2_048;
        assert!(l6_block > scaled, "the L6 block is above the scaled one message: the sync takes it in pieces");
        for n in [scaled + 1, l6_block, 4 * 1024 * 1024] {
            assert!(push_fits_one_frame(n), "a block of {n} B is pushed whole: the push gate reads the real frame");
        }
        assert!(!push_fits_one_frame(tari_comms::protocol::rpc::RPC_MAX_FRAME_SIZE), "and the real frame is still the push's line");
        let src = include_str!("agc_block_relay.rs");
        let gate = &src[src.find("pub(crate) fn push_fits_one_frame").unwrap()..src.find("/// The most bytes a compact push's SECOND call may take").unwrap()];
        for word in ["one_message_limit", "small_sync", "ONE_MESSAGE_LIMIT"] {
            assert!(!gate.contains(word), "the push gate must not read the scaled limit ({word})");
        }
    }
}

#[cfg(test)]
mod story_4_7_tests {
    use tari_comms::protocol::rpc::RpcStatus;

    use super::*;

    /// Story 4.7: only an answer that says "this method is not here" sends the full block (method 8); a refusal or a failure of the compact push is the
    /// peer's answer and is not retried as a full push.
    #[test]
    fn story_4_7_only_a_node_without_method_9_is_sent_the_full_block() {
        assert!(method_not_served(&RpcError::RequestFailed(RpcStatus::not_implemented("no"))));
        assert!(method_not_served(&RpcError::RequestFailed(RpcStatus::unsupported_method("no"))));
        assert!(!method_not_served(&RpcError::RequestFailed(RpcStatus::forbidden("banned"))));
        assert!(!method_not_served(&RpcError::RequestFailed(RpcStatus::general("busy"))));
        assert!(!method_not_served(&RpcError::ReplyTimeout));
    }

    /// The second call's size rule: a request is one RPC frame at most, and the constant is the frame.
    #[test]
    fn story_4_7_the_second_call_fits_one_frame() {
        assert_eq!(COMPACT_SECOND_CALL_MAX, tari_comms::protocol::rpc::RPC_MAX_FRAME_SIZE);
    }
}

#[cfg(test)]
mod story_16_36_tests {
    use std::sync::Mutex;

    use super::*;

    fn peer(n: u16) -> NodeId {
        let mut b = [0u8; NodeId::byte_size()];
        b[..2].copy_from_slice(&n.to_le_bytes());
        NodeId::try_from(&b[..]).unwrap()
    }

    fn block() -> RelayBlock {
        RelayBlock { height: 1, hash: [9u8; 32], bytes: Arc::new(Vec::new()), from_peer: None }
    }

    async fn settle() {
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
    }

    /// B4. `dead` peers never answer a push (a send hangs until `SEND_DEADLINE`, then fails); `honest` peers answer at once; the dead ones are listed
    /// FIRST (the worst order for the honest ones). Bound (derived): an honest peer is pushed at the dispatch if a permit is free for it, i.e. while
    /// `dead + honest <= MAX_CONCURRENT_SENDS` or the dead peers' count leaves room; one that finds none is SKIPPED AND UNRECORDED, so (a) the permits are back
    /// by `SEND_DEADLINE`, (b) each further dispatch of the same block pushes exactly the skipped peers the free permits allow and no honest peer twice, and (c) the honest peer's own poll
    /// (`agc_peer_sync`, every `POLL_INTERVAL`, a separate task that takes no push permit) is never suppressed by the ledger. Hence an honest peer has the block
    /// within `SEND_DEADLINE` plus two `POLL_INTERVAL`s of its arrival. Control: no dead peer, every honest peer pushed once and a second dispatch pushes none.
    #[tokio::test(start_paused = true)]
    async fn story_16_36_b4_peers_that_never_answer_a_push_never_cost_an_honest_peer_its_block() {
        let _turn = crate::drop_counters::counter_turn();
        const HONEST: u16 = 4;
        for dead in [0u16, 1, (MAX_CONCURRENT_SENDS - 1) as u16, MAX_CONCURRENT_SENDS as u16] {
            let pushed: Arc<Mutex<Vec<NodeId>>> = Arc::new(Mutex::new(Vec::new()));
            let log = pushed.clone();
            // C = "is this peer dead": the connection stand-in.
            let send = move |is_dead: bool, p: NodeId, _b: RelayBlock| {
                let log = log.clone();
                async move {
                    if is_dead {
                        time::sleep(SEND_DEADLINE).await;
                        return false;
                    }
                    log.lock().unwrap().push(p);
                    true
                }
            };
            let peers = || (0..dead).map(|n| (peer(n), true)).chain((0..HONEST).map(|n| (peer(1_000 + n), false))).collect::<Vec<_>>();
            let mut ledger = SentLedger::new();
            let permits = Arc::new(Semaphore::new(MAX_CONCURRENT_SENDS));
            let peer_sends = PeerSends::default();
            let (failed_tx, mut failed_rx) = tokio::sync::mpsc::unbounded_channel::<(NodeId, [u8; 32])>();

            dispatch_block(&block(), peers(), &mut ledger, &permits, &peer_sends, &failed_tx, send.clone());
            settle().await;
            let now_pushed = pushed.lock().unwrap().len();
            let room = MAX_CONCURRENT_SENDS.saturating_sub(dead as usize);
            assert_eq!(now_pushed, room.min(HONEST as usize), "{dead} dead: honest peers pushed at the dispatch");
            // The skipped honest peers are UNRECORDED: the ledger has nothing for them.
            for n in 0..HONEST {
                let skipped = !pushed.lock().unwrap().contains(&peer(1_000 + n));
                if skipped {
                    assert_eq!(ledger.sent_to(peer(1_000 + n).as_bytes()), 0, "{dead} dead: a skipped honest peer must stay unrecorded");
                }
            }
            // The stalled pushes end at their deadline: every permit is back.
            time::advance(SEND_DEADLINE + Duration::from_millis(1)).await;
            settle().await;
            assert_eq!(permits.available_permits(), MAX_CONCURRENT_SENDS, "{dead} dead: the permits are back by SEND_DEADLINE");
            while let Ok((p, h)) = failed_rx.try_recv() {
                ledger.forget(p.as_bytes(), &h);
            }
            // The same block again, once per round (the next chance a push has), each after the stalled pushes have ended: while a permit is left over for an honest
            // peer, each round pushes exactly `min(room, still missing)` more, never one twice. With every permit held by dead peers (`dead == MAX_CONCURRENT_SENDS`) a
            // push can serve nobody: that honest peer's block comes by its own poll alone (the accepted limit, trigger: MAX_CONCURRENT_SENDS peers stalling at once).
            let mut rounds = 0u32;
            loop {
                let have = |p: &NodeId| pushed.lock().unwrap().iter().filter(|q| *q == p).count();
                let missing = (0..HONEST).filter(|n| have(&peer(1_000 + n)) == 0).count();
                if missing == 0 || room == 0 || rounds > u32::from(HONEST) {
                    break;
                }
                let before = pushed.lock().unwrap().len();
                dispatch_block(&block(), peers(), &mut ledger, &permits, &peer_sends, &failed_tx, send.clone());
                settle().await;
                time::advance(SEND_DEADLINE + Duration::from_millis(1)).await;
                settle().await;
                while let Ok((p, h)) = failed_rx.try_recv() {
                    ledger.forget(p.as_bytes(), &h);
                }
                assert_eq!(pushed.lock().unwrap().len() - before, room.min(missing), "{dead} dead: round {rounds} pushes the missing honest peers up to the free permits");
                rounds += 1;
            }
            let missing = (0..HONEST).filter(|n| !pushed.lock().unwrap().contains(&peer(1_000 + n))).count();
            assert!(missing == 0 || room == 0, "{dead} dead: {missing} honest peers still unpushed after {rounds} rounds although {room} permits are free per round");
            for n in 0..HONEST {
                let times = pushed.lock().unwrap().iter().filter(|p| **p == peer(1_000 + n)).count();
                if room > 0 {
                    assert_eq!(times, 1, "{dead} dead: honest peer {n} pushed exactly once");
                } else {
                    assert_eq!(times, 0, "{dead} dead: with every permit held a push serves nobody (the poll does)");
                }
            }
            println!("16.36 B4: {dead} dead + {HONEST} honest: {now_pushed} honest pushed at the first dispatch, all of them after {rounds} more round(s) of SEND_DEADLINE {SEND_DEADLINE:?} (0 rounds and 0 pushed means the poll alone)");
        }
    }

    /// B4, the source peer: a block that came FROM a listed honest peer is never pushed back to it, is not recorded for it, and takes no permit; the others are pushed.
    #[tokio::test(start_paused = true)]
    async fn story_16_36_b4_the_peer_a_block_came_from_is_skipped_unrecorded_and_takes_no_permit() {
        let _turn = crate::drop_counters::counter_turn();
        let pushed: Arc<Mutex<Vec<NodeId>>> = Arc::new(Mutex::new(Vec::new()));
        let log = pushed.clone();
        let send = move |_: (), p: NodeId, _b: RelayBlock| {
            let log = log.clone();
            async move {
                log.lock().unwrap().push(p);
                true
            }
        };
        let mut b = block();
        b.from_peer = Some(peer(1_001).as_bytes().to_vec());
        let mut ledger = SentLedger::new();
        let permits = Arc::new(Semaphore::new(MAX_CONCURRENT_SENDS));
        let (failed_tx, _failed_rx) = tokio::sync::mpsc::unbounded_channel::<(NodeId, [u8; 32])>();
        // Hold every permit but the number the others need, so a permit taken for the source peer would show.
        let others = 3usize;
        let _held: Vec<_> = (0..MAX_CONCURRENT_SENDS - others).map(|_| permits.clone().try_acquire_owned().unwrap()).collect();
        let peers = (0..4u16).map(|n| (peer(1_000 + n), ())).collect::<Vec<_>>();
        dispatch_block(&b, peers, &mut ledger, &permits, &PeerSends::default(), &failed_tx, send);
        settle().await;
        let log = pushed.lock().unwrap().clone();
        assert!(!log.contains(&peer(1_001)), "the source peer is never pushed its own block");
        assert_eq!(log.len(), others, "the other three are pushed with the permits left");
        assert_eq!(ledger.sent_to(peer(1_001).as_bytes()), 0, "the source peer is not recorded");
    }
}

#[cfg(test)]
mod story_16_30_tests {
    use tari_common_types::types::FixedHash;
    use tari_core::chain_storage::chain_model_driver::DrivenTip;

    use super::*;
    use crate::drop_counters::count;

    fn peer(n: u8) -> NodeId {
        NodeId::try_from(&[n; NodeId::byte_size()][..]).unwrap()
    }

    fn block_of(len: usize) -> RelayBlock {
        RelayBlock { height: 7, hash: [9u8; 32], bytes: Arc::new(vec![0u8; len]), from_peer: None }
    }

    fn tip(hash: [u8; 32]) -> Option<DrivenTip> {
        Some(DrivenTip { height: 7, hash: FixedHash::from(hash) })
    }

    /// `block_relay.superseded`: the tip moved on. Counted, not a drop, and the unreadable-tip counter does not move.
    #[test]
    fn story_16_30_a_block_that_is_no_longer_the_tip_is_a_supersession() {
        let _turn = crate::drop_counters::counter_turn();
        let (s, u) = (count(DropReason::BlockRelaySuperseded), count(DropReason::BlockRelayTipUnreadable));
        let r: Result<Result<Result<_, String>, String>, String> = Ok(Ok(Ok(tip([1u8; 32]))));
        assert!(!tip_allows_push(r, &block_of(1)));
        assert_eq!((count(DropReason::BlockRelaySuperseded) - s, count(DropReason::BlockRelayTipUnreadable) - u), (1, 0));
        assert_eq!(DropReason::BlockRelaySuperseded.kind(), drop_counters::Kind::Supersession);
        // and the tip itself is pushed, with no counter moving
        let r: Result<Result<Result<_, String>, String>, String> = Ok(Ok(Ok(tip([9u8; 32]))));
        assert!(tip_allows_push(r, &block_of(1)));
        assert_eq!(count(DropReason::BlockRelaySuperseded) - s, 1);
    }

    /// `block_relay.tip_unreadable`: a failed read, a failed task and a timeout each count one.
    #[test]
    fn story_16_30_a_tip_that_could_not_be_read_is_a_counted_drop() {
        let _turn = crate::drop_counters::counter_turn();
        let u = count(DropReason::BlockRelayTipUnreadable);
        let a: Result<Result<Result<Option<DrivenTip>, String>, String>, String> = Ok(Ok(Err("db".into())));
        let b: Result<Result<Result<Option<DrivenTip>, String>, String>, String> = Ok(Err("join".into()));
        let c: Result<Result<Result<Option<DrivenTip>, String>, String>, String> = Err(format!("the tip read took over {TIP_TIMEOUT:?}"));
        for r in [a, b, c] {
            assert!(!tip_allows_push(r, &block_of(1)));
        }
        assert_eq!(count(DropReason::BlockRelayTipUnreadable) - u, 3);
    }

    #[test]
    fn story_16_30_no_connection_list_is_counted() {
        let _turn = crate::drop_counters::counter_turn();
        let before = count(DropReason::BlockRelayNoConnectionList);
        let r: Result<Vec<()>, String> = Err("gone".into());
        assert!(drop_counters::list_or_drop(r, DropReason::BlockRelayNoConnectionList, "a new block goes unpushed").is_none());
        assert_eq!(count(DropReason::BlockRelayNoConnectionList) - before, 1);
    }

    /// `block_relay.no_permit`: a dispatch with every permit held skips each peer, counts one per peer, records nothing and spawns nothing.
    #[tokio::test]
    async fn story_16_30_a_push_skipped_at_the_permit_cap_is_counted() {
        let _turn = crate::drop_counters::counter_turn();
        let before = count(DropReason::BlockRelayNoPermit);
        let permits = Arc::new(Semaphore::new(MAX_CONCURRENT_SENDS));
        let _held: Vec<_> = (0..MAX_CONCURRENT_SENDS).map(|_| permits.clone().try_acquire_owned().unwrap()).collect();
        let (failed_tx, _rx) = tokio::sync::mpsc::unbounded_channel::<(NodeId, [u8; 32])>();
        let mut ledger = SentLedger::new();
        let peers: Vec<(NodeId, ())> = (1..=3u8).map(|n| (peer(n), ())).collect();
        dispatch_block(&block_of(1), peers, &mut ledger, &permits, &PeerSends::default(), &failed_tx, |_c, _p, _b| async { true });
        assert_eq!(count(DropReason::BlockRelayNoPermit) - before, 3);
    }

    /// `block_relay.send_failed`: a timeout and an error each count one and say the ledger should forget; an answered push does not count.
    #[test]
    fn story_16_30_a_push_that_timed_out_or_failed_is_counted() {
        let _turn = crate::drop_counters::counter_turn();
        let before = count(DropReason::BlockRelaySendFailed);
        let started = time::Instant::now();
        let b = block_of(1);
        assert!(!settle_round(&peer(1), &b, None, started));
        assert!(!settle_round(&peer(1), &b, Some(Err("reset".into())), started));
        assert_eq!(count(DropReason::BlockRelaySendFailed) - before, 2);
        // An answered push (accepted, or "needs sync") is the peer's decision, not a drop.
        assert!(settle_round(&peer(1), &b, Some(Ok((tari_core::agc_service::item_relay::PUSH_ALREADY_KNOWN, String::new()))), started));
        assert!(!settle_round(&peer(1), &b, Some(Ok((tari_core::agc_service::item_relay::PUSH_NEEDS_SYNC, String::new()))), started));
        assert_eq!(count(DropReason::BlockRelaySendFailed) - before, 2);
    }

    /// `block_relay.over_frame`: a block over one RPC frame is a deferral (the poll carries it); one that fits is not counted.
    #[test]
    fn story_16_30_a_block_over_one_frame_is_a_deferral() {
        let _turn = crate::drop_counters::counter_turn();
        let before = count(DropReason::BlockRelayOverFrame);
        let frame = tari_comms::protocol::rpc::RPC_MAX_FRAME_SIZE;
        assert!(!over_frame(&peer(1), &block_of(1)));
        assert_eq!(count(DropReason::BlockRelayOverFrame), before);
        assert!(over_frame(&peer(1), &block_of(frame)));
        assert_eq!(count(DropReason::BlockRelayOverFrame) - before, 1);
    }

    #[test]
    fn story_16_30_the_block_queue_dropping_its_oldest_is_counted() {
        let _turn = crate::drop_counters::counter_turn();
        let q = BlockRelayQueue::with_cap(1);
        q.push(block_of(1));
        q.push(block_of(2));
        let before = count(DropReason::BlockRelayQueueFull);
        let mut reported = 0;
        drop_counters::note_queue_drops(DropReason::BlockRelayQueueFull, q.dropped(), &mut reported);
        assert_eq!(count(DropReason::BlockRelayQueueFull) - before, 1);
    }
}

/// ⭐ **Story 20.12a (D-834, E9): the pusher's side.** Virtual time.
#[cfg(test)]
mod story_20_12a_tests {
    use std::sync::Mutex;

    use tari_core::{
        agc_service::item_relay::{PUSH_ADDED, PUSH_ALREADY_KNOWN, PUSH_REFUSED},
        base_node::sync::agc_sync::FREE_PUSHES_PER_RANGE,
    };

    use super::*;

    /// A peer that answers from a script, and counts the calls.
    struct Script {
        answers: Vec<Result<(u32, String), String>>,
        calls: usize,
    }

    fn attempt(s: &mut Script) -> BoxFuture<'_, Result<(u32, String), String>> {
        Box::pin(async move {
            s.calls += 1;
            if s.answers.len() > 1 { s.answers.remove(0) } else { s.answers[0].clone() }
        })
    }

    async fn run_script(answers: Vec<Result<(u32, String), String>>) -> (Result<(u32, String), String>, usize, Duration) {
        let mut s = Script { answers, calls: 0 };
        let started = time::Instant::now();
        let answer = retry_needs_sync(&mut s, started + SEND_DEADLINE, attempt).await;
        (answer, s.calls, started.elapsed())
    }

    fn ok(outcome: u32) -> Result<(u32, String), String> {
        Ok((outcome, String::new()))
    }

    /// An honest pusher told "needs sync" retries, and the block is taken; it stops at the attempt bound; nothing else is retried.
    #[tokio::test(start_paused = true)]
    async fn story_20_12a_a_pusher_told_needs_sync_retries_within_its_bound() {
        let (answer, calls, took) = run_script(vec![ok(PUSH_NEEDS_SYNC), ok(PUSH_ADDED)]).await;
        assert_eq!((answer, calls), (ok(PUSH_ADDED), 2), "the retry delivers the block");
        assert!(took >= RETRY_DELAY && took < SEND_DEADLINE);
        let (answer, calls, took) = run_script(vec![ok(PUSH_NEEDS_SYNC)]).await;
        assert_eq!((answer, calls), (ok(PUSH_NEEDS_SYNC), MAX_ATTEMPTS as usize), "never more than the bound");
        assert!(took >= RETRY_DELAY * (MAX_ATTEMPTS - 1) && took < SEND_DEADLINE, "the waits fit the one deadline");
        for first in [ok(PUSH_ADDED), ok(PUSH_ALREADY_KNOWN), ok(PUSH_REFUSED), Err("reset".to_string())] {
            let (answer, calls, _) = run_script(vec![first.clone()]).await;
            assert_eq!((answer, calls), (first, 1));
        }
    }

    /// A retry that never returns is cut off at the deadline, and the "needs sync" the peer did answer is kept.
    #[tokio::test(start_paused = true)]
    async fn story_20_12a_a_retry_cut_off_by_the_deadline_keeps_the_peers_answer() {
        fn then_hang(calls: &mut usize) -> BoxFuture<'_, Result<(u32, String), String>> {
            Box::pin(async move {
                *calls += 1;
                if *calls > 1 {
                    std::future::pending::<()>().await;
                }
                ok(PUSH_NEEDS_SYNC)
            })
        }
        let mut calls = 0;
        let started = time::Instant::now();
        // under the same outer timeout `send_one` puts around the round
        let round = time::timeout(SEND_DEADLINE, retry_needs_sync(&mut calls, started + SEND_DEADLINE, then_hang)).await;
        assert_eq!(round.expect("the answer, not a timeout"), ok(PUSH_NEEDS_SYNC));
        assert_eq!(calls, 2);
    }

    /// The receiver's per-range budget covers an honest range as its derivation says: 8 pushers, every attempt, 4 blocks a window.
    #[test]
    fn story_20_12a_the_range_budget_covers_the_pushers_retries() {
        assert_eq!(FREE_PUSHES_PER_RANGE, 8 * MAX_ATTEMPTS * 4);
    }

    /// Block pushes have the per-peer cap item pushes have: one peer holds at most `MAX_IN_FLIGHT_PER_PEER` sends, the others are served,
    /// and a send skipped for the cap stays unrecorded so it can be sent later.
    #[tokio::test(start_paused = true)]
    async fn story_20_12a_a_peer_holds_at_most_its_cap_of_block_pushes() {
        let _turn = crate::drop_counters::counter_turn();
        let node = |n: u8| NodeId::try_from(&[n; NodeId::byte_size()][..]).unwrap();
        let sends: Arc<Mutex<Vec<NodeId>>> = Arc::default();
        let log = sends.clone();
        // peer 1 never answers
        let send = move |_: (), p: NodeId, _b: RelayBlock| {
            let log = log.clone();
            async move {
                log.lock().unwrap().push(p.clone());
                if p.as_bytes()[0] == 1 {
                    time::sleep(SEND_DEADLINE).await;
                }
                true
            }
        };
        let mut ledger = SentLedger::new();
        let permits = Arc::new(Semaphore::new(MAX_CONCURRENT_SENDS));
        let peer_sends = PeerSends::default();
        let (failed_tx, _rx) = tokio::sync::mpsc::unbounded_channel::<(NodeId, [u8; 32])>();
        let blocks = MAX_IN_FLIGHT_PER_PEER as u8 + 3;
        let skipped_before = crate::drop_counters::count(DropReason::BlockRelayNoPermit);
        for h in 0..blocks {
            let block = RelayBlock { height: u64::from(h), hash: [h; 32], bytes: Arc::new(Vec::new()), from_peer: None };
            dispatch_block(&block, vec![(node(1), ()), (node(2), ())], &mut ledger, &permits, &peer_sends, &failed_tx, send.clone());
            for _ in 0..20 {
                tokio::task::yield_now().await;
            }
            assert!(peer_sends.held(node(1).as_bytes()) <= MAX_IN_FLIGHT_PER_PEER);
        }
        let count = |n: u8| sends.lock().unwrap().iter().filter(|p| **p == node(n)).count();
        assert_eq!(count(1), MAX_IN_FLIGHT_PER_PEER);
        assert_eq!(crate::drop_counters::count(DropReason::BlockRelayNoPermit) - skipped_before, 3, "each skip is counted");
        assert_eq!(count(2), usize::from(blocks), "the other peer is pushed every block");
        assert_eq!(ledger.sent_to(node(1).as_bytes()), MAX_IN_FLIGHT_PER_PEER, "a skipped send is not recorded");
        assert_eq!(permits.available_permits(), MAX_CONCURRENT_SENDS - MAX_IN_FLIGHT_PER_PEER);
    }
}

/// Story 24.3 (D-845): the node's own doors against an item of the measured migration-proof sizes. Nothing here reads or accepts one; the table is in
/// `docs/security/quantum-playbook.md`.
#[cfg(test)]
mod story_24_3_tests {
    use minotari_app_grpc::tari_rpc::{self, submit_agc_item_request::Item};
    use tari_core::chain_storage::chain_model_driver::{
        DrivenBlock,
        DrivenForkChoice,
        DrivenReorg,
        DrivenTemplate,
        DrivenTip,
        DriverError,
        DriverHealth,
        PaymentSubmitError,
    };

    use super::*;
    use crate::{
        agc_relay::{MAX_CONCURRENT_SENDS as ITEM_SENDS, RETRY_CAP, SEND_DEADLINE as ITEM_DEADLINE},
        grpc::agc_payments::{
            self,
            MAX_FOUNDATION_BYTES,
            MAX_ITEM_BYTES,
            MAX_PAYMENT_BYTES,
            MAX_TERM_CHUNK_BYTES,
            MAX_TERM_REKEY_BYTES,
            MAX_TERM_SEAL_BYTES,
        },
        time_budgets::SLOWEST_LINK_UP_BPS,
    };

    /// A driver no verb of which may be reached: every refusal here is the door's own, before the model is asked.
    struct NeverAsked;
    impl ChainModelDriver for NeverAsked {
        fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
            unreachable!()
        }

        fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
            unreachable!()
        }

        fn apply_block_bytes(&self, _: Vec<u8>) -> Result<DrivenBlock, DriverError> {
            unreachable!()
        }

        fn choose_fork_bytes(&self, _: u64, _: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
            unreachable!()
        }

        fn reorg_or_restore_bytes(&self, _: u64, _: Vec<Vec<u8>>, _: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
            unreachable!()
        }

        fn build_template(&self, _: Vec<u8>, _: usize) -> Result<DrivenTemplate, DriverError> {
            unreachable!()
        }

        fn health(&self) -> Result<DriverHealth, DriverError> {
            unreachable!()
        }

        fn submit_payment(&self, _: Vec<u8>, _: Vec<u8>) -> Result<(), PaymentSubmitError> {
            unreachable!()
        }
    }

    #[tokio::test]
    async fn story_24_3_the_node_doors_against_the_placeholder() {
        // Prover B's and prover A's largest samples `[MEASURED]`, and half over A `[ESTIMATE]` (`bench/pq-migration-proof/RESULTS.md`).
        const SIZES: [usize; 3] = [67_754, 325_869, 488_804];
        let reserved = tari_core::validation::payment::BN254_FR_MODULUS_BE[0] + 1;
        let driver: Arc<dyn ChainModelDriver> = Arc::new(NeverAsked);

        for bound in [MAX_PAYMENT_BYTES, MAX_ITEM_BYTES, MAX_FOUNDATION_BYTES, MAX_TERM_SEAL_BYTES, MAX_TERM_CHUNK_BYTES, MAX_TERM_REKEY_BYTES] {
            assert!(bound < SIZES[0], "DW-1404: no gRPC door takes any of the three sizes ({bound})");
        }
        for size in SIZES {
            let wire = vec![reserved; size];
            // The gRPC message limit is not what refuses it.
            assert!(size < tari_common::MAX_GRPC_MESSAGE_SIZE);
            let request = tari_rpc::SubmitAgcPaymentRequest { payment: wire.clone() };
            let refused = agc_payments::submit(Some(driver.clone()), Vec::new(), request).await.expect_err("DW-1404");
            assert_eq!(refused.code(), tonic::Code::InvalidArgument, "{size} B as a payment");
            for item in [
                Item::Award(wire.clone()),
                Item::StageAction(wire.clone()),
                Item::Cancel(wire.clone()),
                Item::FoundationPayment(wire.clone()),
                Item::TermSeal(wire.clone()),
                Item::TermChunk(wire.clone()),
                Item::TermRekey(wire.clone()),
            ] {
                let request = tari_rpc::SubmitAgcItemRequest { item: Some(item) };
                let refused = agc_payments::submit_item(Some(driver.clone()), Vec::new(), request).await.expect_err("DW-1404");
                assert_eq!(refused.code(), tonic::Code::InvalidArgument, "{size} B as an item");
            }
            // A block that carried one is still pushed whole, under the largest header.
            let whole = size + tari_core::blocks::agc_block::MAX_AGC_HEADER_BYTES + 256;
            assert!(push_fits_one_frame(whole), "{size} B");
            // A compact push's second call carries at most the block, in one frame.
            assert!(whole <= COMPACT_SECOND_CALL_MAX, "{size} B");
        }

        // `[DERIVED]`: on the slowest uplink the node is sized for, one send of any size fits the send deadline when it has the link alone. With every
        // permit sending at once, sharing the link, A and the placeholder do not; B does.
        let millis_alone = |size: usize| size as u128 * 8 * 1_000 / u128::from(SLOWEST_LINK_UP_BPS);
        for (deadline, permits) in [(SEND_DEADLINE, MAX_CONCURRENT_SENDS), (ITEM_DEADLINE, ITEM_SENDS)] {
            for size in SIZES {
                assert!(millis_alone(size) < deadline.as_millis(), "{size} B alone");
            }
            let shared = SIZES.map(|size| millis_alone(size) * permits as u128 > deadline.as_millis());
            assert_eq!(shared, [false, true, true], "DW-2122");
        }
        // `[DERIVED]`: a pending retry keeps its own copy of the item, and the retries are bounded in number, not in bytes.
        assert_eq!(RETRY_CAP * SIZES[2], 250_267_648, "DW-2121");
    }
}
