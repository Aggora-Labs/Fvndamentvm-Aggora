//  Copyright 2020, The Tari Project
//
//  Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
//  following conditions are met:
//
//  1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following
//  disclaimer.
//
//  2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the
//  following disclaimer in the documentation and/or other materials provided with the distribution.
//
//  3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote
//  products derived from this software without specific prior written permission.
//
//  THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
//  INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
//  DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
//  SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
//  SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
//  WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE
//  USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

use std::{
    cmp,
    collections::{HashMap, HashSet, VecDeque, hash_map::Entry},
    time::Duration,
};

use log::*;
use tari_comms::peer_manager::NodeId;
use tokio::{
    sync::{mpsc, oneshot},
    task,
    time,
    time::{Instant, MissedTickBehavior},
};

const LOG_TARGET: &str = "comms::dht::metrics";

/// Number of samples kept for the node-wide message count. A single instance, so it is allocated up front.
const ALL_MESSAGES_RECV_CAPACITY: usize = 100_000;

/// How often the collector drops per-peer entries that have gone quiet. Entries are normally removed when the peer
/// disconnects; this catches the ones whose disconnect was missed.
const STALE_PRUNE_INTERVAL: Duration = Duration::from_secs(10 * 60);

/// A per-peer entry whose newest sample is older than this is dropped at the next prune. If the configured flood-ban
/// timespan is longer, that timespan is used instead, so samples inside the flood-ban window are never pruned.
const STALE_ENTRY_AGE: Duration = Duration::from_secs(60 * 60);

/// DW-2268: the most entries kept for signers that have delivered nothing themselves. A signer is any identity that signed a message a peer passed on, so
/// one relay can name a new one with every message; the entries of delivering peers are bounded by the connections. Twice the default 500 inbound places.
/// At the bound the signer heard from longest ago makes room, so one that is flooding now keeps its count.
const MAX_SIGNER_ENTRIES: usize = 1_000;

#[derive(Debug)]
enum MetricOp {
    Write(MetricWrite),
    Read(MetricRead),
}

#[derive(Debug)]
pub enum MetricWrite {
    MessageReceived(NodeId),
    /// Story 20.17 (E12): a message counted against `from` (the peer that delivered it) was signed by somebody else. It
    /// leaves `from`'s flood count, to be counted in `from`'s separate, wider relayed count; and if it is the first
    /// sighting of the message (`to` is the signer), it is counted against the signer instead.
    MessageRelayed { from: NodeId, to: Option<NodeId> },
    ClearMetrics(NodeId),
    /// The peer's connection ended. Its counts stay, so that reconnecting does not reset them
    Disconnected(NodeId),
    /// Drop the metrics of every peer not in the set
    RetainOnly(HashSet<NodeId>),
}

#[derive(Debug)]
pub enum MetricRead {
    GetMessagesReceivedTimeseries(NodeId, oneshot::Sender<TimeSeries<()>>),
    ExceedingMessagesReceivedRate((usize, Duration), oneshot::Sender<Vec<(NodeId, f32)>>),
    /// The peers that passed on more than this many signed messages of other peers in the current window
    ExceedingRelayedCount(usize, oneshot::Sender<Vec<NodeId>>),
    MessagesReceivedTotalCountInTimespan(Duration, oneshot::Sender<usize>),
}

#[derive(Debug)]
struct MetricsState {
    messages_recv: HashMap<NodeId, TimeSeries<()>>,
    /// DW-2268: the entries of `messages_recv` that exist only because a peer passed on a message they signed, with the time of the last one. At most
    /// [`MAX_SIGNER_ENTRIES`]; a signer that delivers a message itself leaves it.
    signers: HashMap<NodeId, Instant>,
    /// Story 20.17: per delivering peer, the messages it passed on that other peers had signed in its current window:
    /// `(window start, count)`. A counter, not a series: two words a peer, however many it relays.
    relayed_recv: HashMap<NodeId, (Instant, usize)>,
    /// How long a relayed count window lasts: the flood-ban timespan
    relayed_window: Duration,
    all_messages_recv: TimeSeries<()>,
    /// Maximum number of samples kept per peer
    per_peer_capacity: usize,
}

impl MetricsState {
    fn new(per_peer_capacity: usize) -> Self {
        Self {
            messages_recv: HashMap::new(),
            signers: HashMap::new(),
            relayed_recv: HashMap::new(),
            relayed_window: Duration::from_secs(60),
            all_messages_recv: TimeSeries::new(ALL_MESSAGES_RECV_CAPACITY),
            per_peer_capacity,
        }
    }

    pub fn add_message_received(&mut self, node_id: NodeId) {
        self.signers.remove(&node_id);
        match self.messages_recv.entry(node_id) {
            Entry::Occupied(mut entry) => {
                let node_id = entry.key();
                let ts = entry.get();
                debug!(
                    target: LOG_TARGET,
                    "Received {} messages in {:.0?} from `{}`",
                    ts.count().saturating_add(1),
                    ts.timespan().expect("Time series did not contain a data point"),
                    node_id,
                );
                entry.get_mut().inc();
            },
            Entry::Vacant(entry) => {
                // Most peers send few messages, so the series grows as samples arrive instead of being allocated
                // to its full capacity up front
                let mut t = TimeSeries::new_unallocated(self.per_peer_capacity);
                t.inc();
                entry.insert(t);
            },
        }
        self.all_messages_recv.inc();
    }

    /// A message `from` delivered was signed by somebody else. The newest sample of `from` leaves its flood count and is
    /// added to its relayed count (so a peer that passes on a flood is still bounded, just by a wider limit); the
    /// node-wide count is unchanged. If `to` is given, the message also counts against `to`, who signed it.
    pub fn move_message_received(&mut self, from: &NodeId, to: Option<NodeId>) {
        if let Some(series) = self.messages_recv.get_mut(from) {
            series.pop_newest();
        }
        let now = Instant::now();
        let window = self.relayed_window;
        let entry = self.relayed_recv.entry(from.clone()).or_insert((now, 0));
        if now.saturating_duration_since(entry.0) >= window {
            *entry = (now, 0);
        }
        entry.1 = entry.1.saturating_add(1);
        let Some(to) = to else { return };
        if let Some(last) = self.signers.get_mut(&to) {
            *last = now;
        } else if !self.messages_recv.contains_key(&to) {
            self.make_room_for_a_signer();
            self.signers.insert(to.clone(), now);
        }
        match self.messages_recv.entry(to) {
            Entry::Occupied(mut entry) => entry.get_mut().inc(),
            Entry::Vacant(entry) => {
                let mut t = TimeSeries::new_unallocated(self.per_peer_capacity);
                t.inc();
                entry.insert(t);
            },
        }
    }

    /// DW-2268: at the bound, the signer heard from longest ago goes.
    fn make_room_for_a_signer(&mut self) {
        while self.signers.len() >= MAX_SIGNER_ENTRIES {
            let Some(quietest) = self.signers.iter().min_by_key(|(_, last)| **last).map(|(id, _)| id.clone()) else {
                return;
            };
            self.signers.remove(&quietest);
            self.messages_recv.remove(&quietest);
            self.relayed_recv.remove(&quietest);
        }
    }

    /// The peers that have passed on more than `counts` messages of other peers in their current window
    pub fn relayed_get_nodes_exceeding(&self, counts: usize) -> Vec<NodeId> {
        let now = Instant::now();
        self.relayed_recv
            .iter()
            .filter(|(_, (start, count))| *count > counts && now.saturating_duration_since(*start) < self.relayed_window)
            .map(|(node_id, _)| node_id.clone())
            .collect()
    }
    pub fn drop_metrics(&mut self, node_id: &NodeId) {
        self.messages_recv.remove(node_id);
        self.signers.remove(node_id);
        self.relayed_recv.remove(node_id);
    }

    /// Keeps a disconnected peer's counts (upstream Tari #8322). Its entry is then bounded as a signer's is, because
    /// identities are free and a peer can come and go under a new one each time.
    pub fn peer_disconnected(&mut self, node_id: NodeId) {
        if !self.messages_recv.contains_key(&node_id) {
            return;
        }
        if !self.signers.contains_key(&node_id) {
            self.make_room_for_a_signer();
        }
        self.signers.insert(node_id, Instant::now());
    }

    pub fn retain_only(&mut self, node_ids: &HashSet<NodeId>) {
        let num_before = self.messages_recv.len();
        self.messages_recv.retain(|node_id, _| node_ids.contains(node_id));
        self.signers.retain(|node_id, _| node_ids.contains(node_id));
        self.relayed_recv.retain(|node_id, _| node_ids.contains(node_id));
        debug!(
            target: LOG_TARGET,
            "Dropped message metrics for {} peer(s) that are no longer connected",
            num_before.saturating_sub(self.messages_recv.len()),
        );
    }

    /// Drop every per-peer entry whose newest sample is older than `max_age`.
    pub fn prune_stale(&mut self, max_age: Duration) {
        let now = Instant::now();
        let num_before = self.messages_recv.len();
        self.messages_recv.retain(|_, t| match t.newest() {
            Some(newest) => now.saturating_duration_since(newest) <= max_age,
            None => false,
        });
        self.signers.retain(|node_id, _| self.messages_recv.contains_key(node_id));
        self.relayed_recv
            .retain(|_, (start, _)| now.saturating_duration_since(*start) <= max_age);
        let num_pruned = num_before.saturating_sub(self.messages_recv.len());
        if num_pruned > 0 {
            debug!(
                target: LOG_TARGET,
                "Pruned message metrics for {num_pruned} peer(s) with no messages in {max_age:.0?}",
            );
        }
    }

    pub fn message_received_get_timeseries(&self, node_id: &NodeId) -> TimeSeries<()> {
        self.messages_recv.get(node_id).cloned().unwrap_or_default()
    }

    pub fn message_received_get_nodes_exceeding(&self, counts: usize, timespan: Duration) -> Vec<(NodeId, f32)> {
        let since = Instant::now().checked_sub(timespan).unwrap_or_else(Instant::now);
        self.messages_recv
            .iter()
            .filter_map(|(node_id, t)| {
                if t.count_since(since) > counts {
                    Some((node_id.clone(), t.rate()))
                } else {
                    None
                }
            })
            .collect()
    }

    pub fn message_received_get_total_count_in_timespan(&self, timespan: Duration) -> usize {
        let since = Instant::now().checked_sub(timespan).unwrap_or_else(Instant::now);
        self.all_messages_recv.count_since(since)
    }
}

pub struct MetricsCollector {
    stream: mpsc::Receiver<MetricOp>,
    state: MetricsState,
    /// Per-peer entries whose newest sample is older than this are pruned
    stale_entry_age: Duration,
}

impl MetricsCollector {
    /// Spawn the collector. `per_peer_capacity` is the maximum number of message samples kept per peer. It must be
    /// more than the flood-ban message count, so that a flooding peer can be detected. `flood_ban_timespan` is the
    /// flood-ban window: an idle peer entry is kept for at least this long.
    pub fn spawn(per_peer_capacity: usize, flood_ban_timespan: Duration) -> MetricsCollectorHandle {
        let (metrics_tx, metrics_rx) = mpsc::channel(500);
        let metrics_collector = MetricsCollectorHandle::new(metrics_tx);
        let collector = Self {
            stream: metrics_rx,
            state: MetricsState {
                relayed_window: flood_ban_timespan,
                ..MetricsState::new(per_peer_capacity)
            },
            stale_entry_age: cmp::max(STALE_ENTRY_AGE, flood_ban_timespan),
        };
        task::spawn(collector.run());
        metrics_collector
    }

    async fn run(mut self) {
        let first_prune = Instant::now()
            .checked_add(STALE_PRUNE_INTERVAL)
            .unwrap_or_else(Instant::now);
        let mut prune_ticker = time::interval_at(first_prune, STALE_PRUNE_INTERVAL);
        prune_ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                maybe_op = self.stream.recv() => {
                    match maybe_op {
                        Some(op) => self.handle(op),
                        None => break,
                    }
                },
                _ = prune_ticker.tick() => {
                    self.state.prune_stale(self.stale_entry_age);
                },
            }
        }
    }

    fn handle(&mut self, op: MetricOp) {
        use MetricOp::{Read, Write};
        match op {
            Write(write) => self.handle_write(write),
            Read(read) => self.handle_read(read),
        }
    }

    fn handle_write(&mut self, write: MetricWrite) {
        use MetricWrite::{ClearMetrics, Disconnected, MessageReceived, MessageRelayed, RetainOnly};
        match write {
            MessageReceived(node_id) => {
                self.state.add_message_received(node_id);
            },
            MessageRelayed { from, to } => {
                self.state.move_message_received(&from, to);
            },
            Disconnected(node_id) => {
                self.state.peer_disconnected(node_id);
            },
            ClearMetrics(node_id) => {
                self.state.drop_metrics(&node_id);
            },
            RetainOnly(node_ids) => {
                self.state.retain_only(&node_ids);
            },
        }
    }

    fn handle_read(&mut self, query: MetricRead) {
        #[allow(clippy::enum_glob_use)]
        use MetricRead::*;
        match query {
            GetMessagesReceivedTimeseries(node_id, reply) => {
                let _result = reply.send(self.state.message_received_get_timeseries(&node_id));
            },
            ExceedingMessagesReceivedRate((counts, timespan), reply) => {
                let _result = reply.send(self.state.message_received_get_nodes_exceeding(counts, timespan));
            },
            ExceedingRelayedCount(counts, reply) => {
                let _result = reply.send(self.state.relayed_get_nodes_exceeding(counts));
            },
            MessagesReceivedTotalCountInTimespan(timespan, reply) => {
                let _result = reply.send(self.state.message_received_get_total_count_in_timespan(timespan));
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct TimeSeries<T> {
    values: VecDeque<(Instant, T)>,
    capacity: usize,
}

impl<T> TimeSeries<T> {
    pub fn new(capacity: usize) -> Self {
        Self {
            values: VecDeque::with_capacity(capacity),
            capacity,
        }
    }

    /// Create a series that holds at most `capacity` samples, allocating as samples arrive.
    pub fn new_unallocated(capacity: usize) -> Self {
        Self {
            values: VecDeque::new(),
            capacity,
        }
    }

    pub fn empty() -> Self {
        Self {
            values: VecDeque::new(),
            capacity: 100,
        }
    }

    pub fn push(&mut self, item: T) {
        if self.capacity == 0 {
            return;
        }
        debug_assert!(
            self.values.len() <= self.capacity,
            "TimeSeries::values exceeded capacity"
        );
        if self.values.len() == self.capacity {
            self.values.pop_front();
        }
        self.values.push_back((Instant::now(), item));
    }

    pub fn count_since(&self, when: Instant) -> usize {
        self.values.iter().filter(|(t, _)| t >= &when).count()
    }

    pub fn count(&self) -> usize {
        self.values.len()
    }

    /// Removes the most recent sample
    pub fn pop_newest(&mut self) {
        self.values.pop_back();
    }

    /// The time of the most recent sample
    pub fn newest(&self) -> Option<Instant> {
        self.values.back().map(|(i, _)| *i)
    }

    pub fn timespan(&self) -> Option<Duration> {
        self.values.front().map(|(i, _)| i.elapsed())
    }

    /// Return the rate at which samples occur within this timeseries
    pub fn rate(&self) -> f32 {
        self.timespan()
            .map(|timespan| {
                let timespan = timespan.as_secs();
                if timespan == 0 {
                    return 0f32;
                }

                let num_samples = self.values.len();
                num_samples as f32 / timespan as f32
            })
            .unwrap_or(0f32)
    }
}

impl TimeSeries<()> {
    pub fn inc(&mut self) {
        self.push(());
    }
}

impl<T> Default for TimeSeries<T> {
    fn default() -> Self {
        Self::empty()
    }
}

#[derive(Debug, Clone)]
pub struct MetricsCollectorHandle {
    inner: mpsc::Sender<MetricOp>,
}

impl MetricsCollectorHandle {
    fn new(sender: mpsc::Sender<MetricOp>) -> Self {
        Self { inner: sender }
    }

    /// Write the MessageReceived metric for the given `NodeId`. Returning true if the metric was queued for collection,
    /// otherwise false. A metric may not be collected when there are many writes.
    pub fn write_metric_message_received(&mut self, node_id: NodeId) -> bool {
        self.write(MetricWrite::MessageReceived(node_id))
    }

    /// Story 20.17 (E12): a message counted against `from` was signed by somebody else. It moves out of `from`'s flood
    /// count into its relayed count, and, if `to` is the signer (a first sighting), into the signer's flood count.
    /// Returns true if the move was queued; if it is not (the queue is full), the delivering peer stays charged for the
    /// message in its flood count.
    pub fn write_metric_message_relayed(&mut self, from: NodeId, to: Option<NodeId>) -> bool {
        self.write(MetricWrite::MessageRelayed { from, to })
    }

    /// Story 20.17: the peers that passed on more than `counts` messages signed by others within the flood-ban timespan
    pub async fn get_relayed_exceeding(&mut self, counts: usize) -> Result<Vec<NodeId>, MetricsError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.inner
            .send(MetricOp::Read(MetricRead::ExceedingRelayedCount(counts, reply_tx)))
            .await?;
        reply_rx.await.map_err(Into::into)
    }

    /// Clear the metrics for a `NodeId`. Err is returned if the metric collector has been shut down.
    pub async fn clear_metrics(&mut self, node_id: NodeId) -> Result<(), MetricsError> {
        self.inner
            .send(MetricOp::Write(MetricWrite::ClearMetrics(node_id)))
            .await
            .map_err(Into::into)
    }

    /// Record that a peer's connection ended. Err is returned if the metric collector has been shut down.
    pub async fn peer_disconnected(&mut self, node_id: NodeId) -> Result<(), MetricsError> {
        self.inner
            .send(MetricOp::Write(MetricWrite::Disconnected(node_id)))
            .await
            .map_err(Into::into)
    }

    /// Drop the metrics of every peer not in `node_ids`. Err is returned if the metric collector has been shut down.
    pub async fn retain_only(&mut self, node_ids: HashSet<NodeId>) -> Result<(), MetricsError> {
        self.inner
            .send(MetricOp::Write(MetricWrite::RetainOnly(node_ids)))
            .await
            .map_err(Into::into)
    }

    fn write(&mut self, write: MetricWrite) -> bool {
        match self.inner.try_send(MetricOp::Write(write)) {
            Ok(_) => true,
            Err(err) => {
                warn!(target: LOG_TARGET, "Failed to write metric: {err:?}");
                false
            },
        }
    }

    /// Get (NodeId, messages per second) tuples that exceed the given number of messages within the given time
    pub async fn get_messages_received_timeseries(&mut self, node_id: NodeId) -> Result<TimeSeries<()>, MetricsError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.inner
            .send(MetricOp::Read(MetricRead::GetMessagesReceivedTimeseries(
                node_id, reply_tx,
            )))
            .await?;
        reply_rx.await.map_err(Into::into)
    }

    /// Get (NodeId, messages per second) tuples that exceed the given number of messages within the given time
    pub async fn get_message_rates_exceeding(
        &mut self,
        counts: usize,
        timespan: Duration,
    ) -> Result<Vec<(NodeId, f32)>, MetricsError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.inner
            .send(MetricOp::Read(MetricRead::ExceedingMessagesReceivedRate(
                (counts, timespan),
                reply_tx,
            )))
            .await?;
        reply_rx.await.map_err(Into::into)
    }

    pub async fn get_total_message_count_in_timespan(&mut self, timespan: Duration) -> Result<usize, MetricsError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.inner
            .send(MetricOp::Read(MetricRead::MessagesReceivedTotalCountInTimespan(
                timespan, reply_tx,
            )))
            .await?;
        reply_rx.await.map_err(Into::into)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum MetricsError {
    #[error("Internal channel closed unexpectedly")]
    ChannelClosedUnexpectedly,
    #[error("Reply unexpectedly cancelled")]
    ReplyCancelled,
}

impl<T> From<mpsc::error::SendError<T>> for MetricsError {
    fn from(_: mpsc::error::SendError<T>) -> Self {
        MetricsError::ChannelClosedUnexpectedly
    }
}

impl From<oneshot::error::RecvError> for MetricsError {
    fn from(_: oneshot::error::RecvError) -> Self {
        MetricsError::ReplyCancelled
    }
}

#[cfg(test)]
mod test {
    use tari_utilities::ByteArray;

    use super::*;

    const FLOOD_BAN_MAX_MSG_COUNT: usize = 1000;
    const PER_PEER_CAPACITY: usize = FLOOD_BAN_MAX_MSG_COUNT + 1;
    const FLOOD_BAN_TIMESPAN: Duration = Duration::from_secs(60);

    fn node_id(byte: u8) -> NodeId {
        NodeId::from_canonical_bytes(&[byte; NodeId::byte_size()]).unwrap()
    }

    fn numbered(n: u64) -> NodeId {
        let mut bytes = [0u8; NodeId::byte_size()];
        bytes[..8].copy_from_slice(&n.to_be_bytes());
        NodeId::from_canonical_bytes(&bytes).unwrap()
    }

    /// V20.6-2 (DW-2268): one relay, under its relayed limit, passes on first sightings signed by fresh identities. Every signer got its own entry, kept
    /// for an hour, so the table grew with the attacker's signing keys, not with connections.
    #[tokio::test(start_paused = true)]
    async fn v20_6_2_signers_relayed_by_one_peer_do_not_grow_the_table_without_bound() {
        const RELAYED_PER_WINDOW: u64 = 11_999; // the relayed limit is 1,000 x 12 = 12,000 a window
        const WINDOWS: u64 = 10;
        let mut state = MetricsState::new(PER_PEER_CAPACITY);
        state.relayed_window = FLOOD_BAN_TIMESPAN;
        let relay = node_id(1);
        let mut n: u64 = 0;
        for _ in 0..WINDOWS {
            for _ in 0..RELAYED_PER_WINDOW {
                n += 1;
                state.add_message_received(relay.clone());
                state.move_message_received(&relay, Some(numbered(n)));
            }
            // The relay is never banned: it stays under its relayed limit
            assert!(state.relayed_get_nodes_exceeding(FLOOD_BAN_MAX_MSG_COUNT * 12).is_empty());
            time::advance(FLOOD_BAN_TIMESPAN).await;
            state.prune_stale(STALE_ENTRY_AGE);
        }
        // The relay's own entry, and at most the bound of signers
        assert!(
            state.messages_recv.len() <= MAX_SIGNER_ENTRIES + 1 && state.signers.len() <= MAX_SIGNER_ENTRIES,
            "{} per-signer entries from ONE relay in {} s",
            state.messages_recv.len(),
            WINDOWS * FLOOD_BAN_TIMESPAN.as_secs()
        );
    }

    /// DW-2268, the other side: the bound does not hide a flood. A signer that floods through a relay is still caught among thousands of fresh ones, and a
    /// peer that delivers its own messages is never pushed out by signers.
    #[tokio::test(start_paused = true)]
    async fn dw_2268_a_flooding_signer_and_a_delivering_peer_keep_their_counts_among_fresh_signers() {
        let mut state = MetricsState::new(PER_PEER_CAPACITY);
        let (relay, flooder, peer) = (node_id(1), node_id(2), node_id(3));
        state.add_message_received(peer.clone());
        // One that was only a signer and then delivers a message itself is a delivering peer from then on.
        let joined = node_id(4);
        state.add_message_received(relay.clone());
        state.move_message_received(&relay, Some(joined.clone()));
        state.add_message_received(joined.clone());
        for n in 0..(FLOOD_BAN_MAX_MSG_COUNT as u64 + 1) {
            for fresh in 0..3 {
                state.move_message_received(&relay, Some(numbered(1_000_000 + n * 3 + fresh)));
            }
            state.move_message_received(&relay, Some(flooder.clone()));
            time::advance(Duration::from_millis(50)).await;
        }
        let over: Vec<NodeId> = state
            .message_received_get_nodes_exceeding(FLOOD_BAN_MAX_MSG_COUNT, FLOOD_BAN_TIMESPAN)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(over, vec![flooder]);
        assert_eq!(state.message_received_get_timeseries(&peer).count(), 1);
        assert_eq!(state.message_received_get_timeseries(&joined).count(), 2);
        assert!(state.signers.len() <= MAX_SIGNER_ENTRIES);
    }

    #[test]
    fn it_allocates_peer_entries_lazily() {
        let mut state = MetricsState::new(PER_PEER_CAPACITY);
        state.add_message_received(node_id(1));
        let ts = state.messages_recv.get(&node_id(1)).unwrap();
        assert_eq!(ts.count(), 1);
        assert!(
            ts.values.capacity() < PER_PEER_CAPACITY,
            "per-peer series was preallocated to {} samples",
            ts.values.capacity()
        );
    }

    /// Story 12.5c (Tari PR 8110), measured: before the fix every peer that sent one message was given a series
    /// preallocated to 11,000 samples (about 176 KB). A flood of one-message peers must now cost a small, constant
    /// amount each, so a peer forces no memory on the node beyond what its own messages need.
    #[test]
    fn a_peer_that_sends_one_message_costs_under_one_kib() {
        const NUM_PEERS: usize = 1_000;
        const OLD_BYTES_PER_PEER: usize = 11_000 * 16;
        let mut state = MetricsState::new(PER_PEER_CAPACITY);
        for i in 0..NUM_PEERS {
            let mut bytes = [0u8; NodeId::byte_size()];
            bytes[..8].copy_from_slice(&(i as u64).to_be_bytes());
            state.add_message_received(NodeId::from_canonical_bytes(&bytes).unwrap());
        }
        let allocated: usize = state
            .messages_recv
            .values()
            .map(|ts| ts.values.capacity() * std::mem::size_of_val(ts.values.front().unwrap()))
            .sum();
        assert_eq!(state.messages_recv.len(), NUM_PEERS);
        assert!(
            allocated / NUM_PEERS < 1024,
            "one-message peers cost {} bytes each (the old preallocation was {OLD_BYTES_PER_PEER})",
            allocated / NUM_PEERS
        );
    }

    #[tokio::test(start_paused = true)]
    async fn it_evicts_the_oldest_sample_beyond_the_cap() {
        let mut state = MetricsState::new(PER_PEER_CAPACITY);
        state.add_message_received(node_id(1));
        time::advance(Duration::from_secs(1)).await;
        let after_first = Instant::now();
        for _ in 0..PER_PEER_CAPACITY {
            state.add_message_received(node_id(1));
        }
        let ts = state.messages_recv.get(&node_id(1)).unwrap();
        assert_eq!(ts.count(), PER_PEER_CAPACITY);
        // The first sample was evicted, all remaining samples are newer
        assert_eq!(ts.count_since(after_first), PER_PEER_CAPACITY);
    }

    #[tokio::test(start_paused = true)]
    async fn it_detects_flooding_at_max_count_plus_one() {
        let timespan = Duration::from_secs(60);
        let mut state = MetricsState::new(PER_PEER_CAPACITY);
        for _ in 0..FLOOD_BAN_MAX_MSG_COUNT {
            state.add_message_received(node_id(1));
        }
        assert!(
            state
                .message_received_get_nodes_exceeding(FLOOD_BAN_MAX_MSG_COUNT, timespan)
                .is_empty()
        );

        state.add_message_received(node_id(1));
        let exceeding = state.message_received_get_nodes_exceeding(FLOOD_BAN_MAX_MSG_COUNT, timespan);
        assert_eq!(exceeding.len(), 1);
        assert_eq!(exceeding.first().map(|(n, _)| n), Some(&node_id(1)));

        // Still detected once the cap is reached and old samples are being evicted
        for _ in 0..500 {
            state.add_message_received(node_id(1));
        }
        let exceeding = state.message_received_get_nodes_exceeding(FLOOD_BAN_MAX_MSG_COUNT, timespan);
        assert_eq!(exceeding.len(), 1);
    }

    #[test]
    fn it_retains_only_the_listed_peers() {
        let mut state = MetricsState::new(PER_PEER_CAPACITY);
        state.add_message_received(node_id(1));
        state.add_message_received(node_id(2));
        state.add_message_received(node_id(3));

        let keep = [node_id(1), node_id(3)].into_iter().collect::<HashSet<_>>();
        state.retain_only(&keep);

        assert!(state.messages_recv.contains_key(&node_id(1)));
        assert!(!state.messages_recv.contains_key(&node_id(2)));
        assert!(state.messages_recv.contains_key(&node_id(3)));
    }

    #[tokio::test(start_paused = true)]
    async fn it_prunes_stale_entries_at_the_next_tick() {
        let mut collector = MetricsCollector::spawn(PER_PEER_CAPACITY, FLOOD_BAN_TIMESPAN);
        let old_peer = node_id(1);
        let recent_peer = node_id(2);

        // t = 0
        assert!(collector.write_metric_message_received(old_peer.clone()));
        let ts = collector
            .get_messages_received_timeseries(old_peer.clone())
            .await
            .unwrap();
        assert_eq!(ts.count(), 1);

        // t = 50 min
        time::sleep(Duration::from_secs(50 * 60)).await;
        assert!(collector.write_metric_message_received(recent_peer.clone()));
        let ts = collector
            .get_messages_received_timeseries(recent_peer.clone())
            .await
            .unwrap();
        assert_eq!(ts.count(), 1);

        // t = 65 min. The old entry went stale after 60 min, but there has been no prune tick since then
        time::sleep(Duration::from_secs(15 * 60)).await;
        let ts = collector
            .get_messages_received_timeseries(old_peer.clone())
            .await
            .unwrap();
        assert_eq!(ts.count(), 1);

        // t = 75 min. The 70 min tick pruned the old entry and kept the recent one
        time::sleep(Duration::from_secs(10 * 60)).await;
        let ts = collector.get_messages_received_timeseries(old_peer).await.unwrap();
        assert_eq!(ts.count(), 0);
        let ts = collector.get_messages_received_timeseries(recent_peer).await.unwrap();
        assert_eq!(ts.count(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn it_keeps_idle_entries_within_a_long_flood_ban_timespan() {
        let flood_ban_timespan = Duration::from_secs(2 * 60 * 60);
        let mut collector = MetricsCollector::spawn(PER_PEER_CAPACITY, flood_ban_timespan);
        let peer = node_id(1);

        // t = 0
        assert!(collector.write_metric_message_received(peer.clone()));
        let ts = collector.get_messages_received_timeseries(peer.clone()).await.unwrap();
        assert_eq!(ts.count(), 1);

        // t = 75 min. Idle for more than 1 h, but still inside the 2 h flood-ban timespan, so the 70 min tick kept it
        time::sleep(Duration::from_secs(75 * 60)).await;
        let ts = collector.get_messages_received_timeseries(peer.clone()).await.unwrap();
        assert_eq!(ts.count(), 1);

        // t = 135 min. The 130 min tick pruned it: it has been idle for longer than the timespan
        time::sleep(Duration::from_secs(60 * 60)).await;
        let ts = collector.get_messages_received_timeseries(peer).await.unwrap();
        assert_eq!(ts.count(), 0);
    }

    #[tokio::test]
    async fn it_retains_only_via_the_handle() {
        let mut collector = MetricsCollector::spawn(PER_PEER_CAPACITY, FLOOD_BAN_TIMESPAN);
        assert!(collector.write_metric_message_received(node_id(1)));
        assert!(collector.write_metric_message_received(node_id(2)));

        let keep = [node_id(1)].into_iter().collect::<HashSet<_>>();
        collector.retain_only(keep).await.unwrap();

        let ts = collector.get_messages_received_timeseries(node_id(1)).await.unwrap();
        assert_eq!(ts.count(), 1);
        let ts = collector.get_messages_received_timeseries(node_id(2)).await.unwrap();
        assert_eq!(ts.count(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn story_20_29_reconnecting_does_not_reset_a_peers_count() {
        let mut collector = MetricsCollector::spawn(PER_PEER_CAPACITY, FLOOD_BAN_TIMESPAN);
        let peer = node_id(1);
        for _ in 0..3 {
            assert!(collector.write_metric_message_received(peer.clone()));
        }
        collector.peer_disconnected(peer.clone()).await.unwrap();
        assert!(collector.write_metric_message_received(peer.clone()));
        let ts = collector.get_messages_received_timeseries(peer).await.unwrap();
        assert_eq!(ts.count(), 4);
    }

    #[tokio::test(start_paused = true)]
    async fn story_20_29_the_counts_of_disconnected_peers_are_bounded() {
        let mut state = MetricsState::new(PER_PEER_CAPACITY);
        for n in 0..(MAX_SIGNER_ENTRIES as u64 + 10) {
            state.add_message_received(numbered(n));
            state.peer_disconnected(numbered(n));
            time::advance(Duration::from_millis(1)).await;
        }
        assert_eq!(state.messages_recv.len(), MAX_SIGNER_ENTRIES);
    }
}
