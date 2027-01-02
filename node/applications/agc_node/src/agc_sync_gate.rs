// Copyright 2026. The AggoraCoin Project
//
// Story 12.15 (D-216 §2 items 1 and 6; DW-571, DW-568): **the sync gate is kept by verified work.** ⛔ P4: this decides WHICH PEER MAY DRIVE A
// REORGANISATION, and so which chain a node reaches (a pushed block only extends the tip).
//
// The old gate was a bare lock that went to whichever poll task reached it first with a claim above ours. A claim is an unauthenticated `u128`,
// so one inbound stranger could take the door, hold it just under the request deadline, and do it again for ever, at the price of a key.
// "The gate goes to the heaviest claim" is REJECTED (D-216): the claim is free, and a heavier claim that pre-empts would let a liar kill any
// honest sync every two seconds. The claim only OPENS a sync (it is pinned into the sync, Story 12.14); the gate is kept by verified work.
//
// - **Order of claimants:** (1) peers with live standing in the proven ledger (Story 20.5: a block they delivered was applied; it expires), (2) peers this node dialed or `force_sync_peers` names, (3) inbound strangers;
//   arrival order within a class, and NEVER the size of a claim (Story 20.10: the claim is free, so a larger one must not win a tie).
//   Everything the gate knows about who is waiting comes from the polls themselves (a peer asks again each tick); a waiter not seen for
//   `WAITER_TTL` is forgotten, and an inbound stranger is served only after `STRANGER_SEASONING`, so a dialed peer polled in the same tick
//   is not beaten to a free gate by a stranger that merely answered first.
// - **Pre-emption:** a proven peer may take the gate from a holder that is not itself proven, only while that holder has verified NO
//   header (nothing of ours is touched before the first verified header). A sync that has delivered a verified header is never pre-empted.
//   ⭐ Story 18.8 (DW-603): the check and the taking are ONE compare-and-swap of the progress counter (`Lease::try_preempt`); the flag it leaves makes the sync start no
//   chain-changing call, and a pre-empted holder reads zero verified work.
// - **The waiter table (Story 18.8, DW-604):** a waiter that disconnected, was skipped (not heavier) or boxed is dropped at once, and a full table of strangers makes room
//   for a better class (the lowest class, newest waiter goes), so free ids cannot keep a dialed or proven peer out.
// - **The 15 s rule and the ceiling** are kept by `agc_peer_sync::sync_and_report`: no verified progress by `ZERO_WORK_LIMIT` loses the
//   gate and its claims read `NotHeavier` for the ban period (the bounded [`NotHeavierBox`]); a whole sync ends at its ceiling
//   (`declared x PER_BLOCK_BUDGET + SYNC_SLACK`, `declared` the blocks above the fork the split search found: Story 20.11); ⭐ Story 18.8 (DW-606) adds the pace floor (`pace_floor`: the ceiling's own rate at every instant, kept per lane, headers and bodies, by `lane_behind`: Story 20.11), so a peer
//   that verifies one step and drips the next is not left to the ceiling. **Slowness is never a ban.**
//   ⭐ Story 20.4 (D-834): a piece of `t/agcsync/2` counts only when full (or completing its block), provisionally until its block passes its header, and its stream
//   is held to the same rate in bytes (`piece_pace`). Every exit of a sync judges the claim (`agc_peer_sync::sync_and_report`).
//
// ⭐ **Story 20.10 (D-834, E6): a fair gate, with a STATED bound.** (1) Ties break by arrival, never by a claim. (2) A DIALED peer's age counts across classes:
// the oldest dialed waiter is served ahead of the class order once it has waited [`DIALLED_PERIOD`], or once [`MAX_NO_PROGRESS_GRANTS`] grants in a row did not
// move the tip (the fair turn); a fair turn is never pre-empted. (3) An inbound stranger gets one turn per address range per [`STRANGER_RANGE_INTERVAL`], read as
// Stories 18.9 and 20.3 read a range (`pool_address_group`), so free identities of one range share ONE turn and no number of them lengthens a dialed peer's wait.
// After its turn a range goes to the back of the queue, so a stranger waits for at most the turn in progress and one turn of each range that
// came before it, not for every identity.
// **The bound** ([`dialled_grant_bound`], [`DIALLED_GRANT_BOUND`]): a peer this node dialed is granted within `DIALLED_PERIOD + d x (turn + WAITER_TTL) + WAITER_TTL`,
// `d` dialed peers waiting and `turn` the longest hold of a grant, whatever the number of hostile identities. It holds because after `DIALLED_PERIOD` every grant
// goes to the dialed waiters in order of arrival, and a dialed waiter's arrival is fixed while it keeps polling (nobody arriving later can pass it).
// **One early turn:** a seed that this node dialled because every peer refused it the old blocks (`archive_search.rs`) has its fair turn at once, one for
// each dial, so at most one a minute. Nothing a peer says or does gives it this, and the turn is held to every rule above. In the bound it is one more
// grant that may come before a waiting peer.
//
// Node policy, never consensus, never `mechanisms.md` §2. `[CANDIDATE]`; nothing here clears I-9.
use std::{
    collections::HashMap,
    sync::{atomic::{AtomicBool, AtomicU64}, Arc, Mutex},
    time::Duration,
};

use tari_comms::{connection_manager::PoolAddressGroup, peer_manager::NodeId};
use tari_core::{
    agc_service::ProvenLedger,
    base_node::sync::agc_sync::{CatchUp, PiecePace, SyncLanes, HEADER_ASK_BATCH, MAX_AGC_SYNC_HEADERS, PREEMPTED_FLAG},
};
use tari_utilities::ByteArray;
use tokio::{sync::Notify, time::Instant};

use crate::agc_peer_sync::{POLL_INTERVAL, TIP_TIMEOUT};

/// A holder with no verified progress after this loses the gate (D-216: fixed at 15 s).
pub const ZERO_WORK_LIMIT: Duration = Duration::from_secs(15);

/// **Chosen by the dev (D-216 leaves it open):** what one block of the declared sync may take, on a link and a chain-model thread the network
/// runs on. ⭐ Story 20.11 (E7): the blocks it is multiplied by are the ones ABOVE THE FORK THE SPLIT SEARCH FOUND (`SyncLanes::declared`), never the height a
/// peer claims, so a sync one block above the common ancestor gets [`sync_ceiling`]`(1)` = 35 s however high the chain is, and a branch of 1,440 blocks
/// (`MAX_REWIND_DEPTH`) about two hours. Until a fork is found the ceiling is [`SYNC_SLACK`] plus one block, which is what the slack is for.
pub const PER_BLOCK_BUDGET: Duration = Duration::from_secs(5);

/// **Chosen by the dev:** the fixed part of a sync's ceiling (connect, split search, header batch).
pub const SYNC_SLACK: Duration = Duration::from_secs(30);

/// The whole-sync ceiling for a sync that declared `declared_len` blocks: `declared_len x PER_BLOCK_BUDGET + SYNC_SLACK`. The caller's `declared_len` is the blocks above the
/// fork found (summed over the rounds of the sync), at most [`MAX_AGC_SYNC_HEADERS`] (what [`MAX_TURN`] and Story 20.10's bound are written for).
pub fn sync_ceiling(declared_len: u64) -> Duration {
    let blocks = u32::try_from(declared_len.clamp(1, MAX_AGC_SYNC_HEADERS)).unwrap_or(u32::MAX);
    PER_BLOCK_BUDGET.saturating_mul(blocks).saturating_add(SYNC_SLACK)
}

/// **Story 18.8 (DW-606): the pace floor, the ceiling's own rate applied at every instant.** The ceiling already says what an honest sync may take: one block per
/// [`PER_BLOCK_BUDGET`] after [`SYNC_SLACK`]. The 15 s rule judged only the FIRST verified step, so a peer that verified one step and then dripped one just under
/// 15 s held the gate to the end of that ceiling (up to two hours for a 1,440-block branch). Now at time `t` of a sync the peer must show
/// `(t - SYNC_SLACK) / PER_BLOCK_BUDGET` verified units (a header past the proof-of-work gate, a block body matched to its header: real work it has done), or it loses the
/// gate as a zero-work holder does (boxed `NotHeavier`, never a ban, not credited `proven`). **No new constant:** both numbers are the ceiling's.
/// **The margin for an honest peer on THIN hardware:** the headers of a round are credited as they pass the gate, in chunks of `HEADER_GATE_CHUNK`, and each is a unit,
/// so an honest peer is far ahead of this line through the header phase (a 1,440-header round is 1,440 units: 7,200 s of line, which [`NothingNew`] keeps
/// from being spent on nothing), and in the body phase it is held
/// to the rate its own ceiling already grants it, so a sync that would finish inside its ceiling is never cut by this line. The line is zero until `SYNC_SLACK`, so
/// the first step still has the whole `ZERO_WORK_LIMIT` and then some.
pub fn pace_floor(elapsed: Duration) -> u64 {
    (elapsed.saturating_sub(SYNC_SLACK).as_millis() / PER_BLOCK_BUDGET.as_millis().max(1)) as u64
}

/// **Story 20.11 (D-834, E7): the pace floor, one line for each lane.** A round's HEADERS are held to [`pace_floor`] of the time the sync has spent fetching headers, and its BODIES to
/// [`pace_floor`] of the time spent on bodies, each over the units earned in its own phase, the times summed over the rounds so a restarted round regains no grace (`SyncLanes::read`). So a burst of headers (a peer that copies
/// the honest chain's next 1,440 headers earns 1,440 units in a second) pre-pays the header line and NOTHING of the bodies': it must then deliver a body for
/// each [`PER_BLOCK_BUDGET`] after [`SYNC_SLACK`] from the start of the bodies. Built on Story 20.4's provisional piece credit (a piece is a body unit while its
/// block is held, and is taken back if the block fails), and Story 20.10's bound is untouched (it reads [`MAX_TURN`], `ZERO_WORK_LIMIT` and the cut, none of which
/// moves). `verified` is the whole counter, flag masked; `false` while nothing was verified (the 15 s rule's case); a sync whose first round has not begun reads as in the header lane since `sync_started`.
pub fn lane_behind(lanes: &SyncLanes, verified: u64, now: tokio::time::Instant, sync_started: tokio::time::Instant) -> bool {
    // Story 20.13: headers that arrived and are not verified yet count in the header lane (so a peer that drips headers is held to the line), and ONLY there:
    // they are not verified work (`Lease::verified`), so the zero-work rule and pre-emption never read them.
    let verified = verified.saturating_add(lanes.arrived());
    if verified == 0 {
        return false;
    }
    let r = lanes.read(verified, now, sync_started);
    // This line asks how fast the peer sends, not whether it is new (that is `NothingNew`'s question): what had to come again counts in both lanes.
    let again = if r.in_bodies { 0 } else { lanes.repeated_headers() };
    r.units.saturating_add(again) < pace_floor(r.time)
}

/// **The longest a sync may wait for its peer with nothing new**, in headers and bodies alike: the ceiling of one batch, so the slowest batch the
/// pace line allows still arrives inside it. A peer whose tip moved has this long to send again what this node already saw: 1,440 headers on a thin
/// link take about 41 s, and at the slowest pace allowed it is 70 blocks. It is also the longest hold of a peer whose branch is too deep.
/// **No new constant:** both numbers are the ceiling's.
pub const NOTHING_NEW_LIMIT: Duration = Duration::from_secs(PER_BLOCK_BUDGET.as_secs() * HEADER_ASK_BATCH + SYNC_SLACK.as_secs());

/// **Is a sync still showing this node something new?** The pace line lets a burst of headers pay for hours of the header lane, and counts what is
/// sent again, which is right only while something new is coming too. This is the time with nothing to show for it: it grows with the time spent
/// waiting for the peer (not with this node's own switch to a branch), and each unit of work that is new to the sync ([`SyncLanes::new_units`])
/// takes [`PER_BLOCK_BUDGET`] off it, never below zero, so nothing is saved up.
#[derive(Default)]
pub struct NothingNew {
    idle: Duration,
    waited: Duration,
    units: u64,
}

impl NothingNew {
    /// Read the lanes at `now`: has the sync waited [`NOTHING_NEW_LIMIT`] without new work? `false` while nothing was verified, which is the
    /// zero-work rule's case.
    pub fn too_long(&mut self, lanes: &SyncLanes, verified: u64, now: tokio::time::Instant) -> bool {
        let (waited, units) = (lanes.waited(now), lanes.new_units());
        let paid = PER_BLOCK_BUDGET.saturating_mul(u32::try_from(units.saturating_sub(self.units)).unwrap_or(u32::MAX));
        self.idle = (self.idle + waited.saturating_sub(self.waited)).saturating_sub(paid);
        (self.waited, self.units) = (waited, units);
        verified > 0 && self.idle > NOTHING_NEW_LIMIT
    }
}

/// **Story 20.4 (D-834, E5): the same line, for the bytes of a block taken in pieces** ([`PiecePace`]): one full piece for each
/// [`PER_BLOCK_BUDGET`] after [`SYNC_SLACK`] from the block's START, with nothing borrowed from the headers credited before it. So the minimum
/// byte rate is `BLOCK_PIECE_BYTES` a `PER_BLOCK_BUDGET` (the rate at which an honest transfer earns exactly the pace floor), which the
/// slowest supported upload carries (`time_budgets.rs`). **No new constant:** both numbers are the ceiling's. Under it is dripping: never a ban.
pub fn piece_pace() -> PiecePace {
    PiecePace { step: PER_BLOCK_BUDGET, grace: SYNC_SLACK }
}

/// How often the pace is checked (a poll).
pub const PACE_CHECK: Duration = POLL_INTERVAL;

/// A waiter not heard from for this long is forgotten. ⭐ Story 20.10: it must cover the longest gap between two asks of a LIVE peer, or a slow honest peer
/// would lose its place (and its age) each cycle: a poll is the seed-credit mark, the tip request and our own tip read (each under [`TIP_TIMEOUT`]) and then the ask,
/// and the next poll starts at the next tick. (Waiters of peers that disconnected leave at once through `retain_connected`; this is the backstop for a connected peer that
/// went silent, which idles a free gate for at most this long.)
const WAITER_TTL: Duration = Duration::from_secs(3 * TIP_TIMEOUT.as_secs() + POLL_INTERVAL.as_secs());

/// An inbound stranger is served only after it has waited this long, which gives a dialed or proven peer polled in the same tick time to ask.
const STRANGER_SEASONING: Duration = Duration::from_secs(POLL_INTERVAL.as_secs() / 2);

/// **Story 20.10: the period within which a peer this node dialed is tried.** A dialed waiter that has waited this long is served ahead of the class order.
pub const DIALLED_PERIOD: Duration = Duration::from_secs(120);

/// **Story 20.10: the cap on consecutive grants that did not move the tip.** After this many in a row the next grant is a fair turn: the oldest dialed waiter, whatever
/// its class. A grant whose sync applied a block resets the count.
pub const MAX_NO_PROGRESS_GRANTS: u32 = 2;

/// **Story 20.10: one turn per address range for inbound strangers.** A stranger of a range that took a turn less than this long ago is not served, whoever else of
/// that range asks. A source with no range (loopback, an exempt source) is not limited here.
pub const STRANGER_RANGE_INTERVAL: Duration = Duration::from_secs(60);

/// **Story 20.10: the dialed peers the stated bound is written for** (the outbound pool and `force_sync_peers` of a node, far below this).
pub const MAX_DIALLED_WAITERS: u32 = 16;

/// **Story 20.10: the longest a grant may be held:** the ceiling of a sync that declares the most blocks (`sync_ceiling(MAX_AGC_SYNC_HEADERS)`, written as a
/// constant expression of the ceiling's own numbers).
pub const MAX_TURN: Duration = Duration::from_secs(PER_BLOCK_BUDGET.as_secs() * MAX_AGC_SYNC_HEADERS + SYNC_SLACK.as_secs());

/// **Story 20.10, THE STATED BOUND, for `dialled` peers this node dialed waiting and a longest hold of `turn` a grant:** a dialed peer that keeps asking is granted the
/// gate within `DIALLED_PERIOD + dialled x (turn + WAITER_TTL) + WAITER_TTL`. Derivation: from its first ask the peer waits at most [`DIALLED_PERIOD`] to be due; from
/// then every grant goes to the dialed waiters in arrival order, so at most `dialled` grants (the holder in progress and the dialed waiters that arrived before it)
/// come first, each held at most `turn` and followed by at most one [`WAITER_TTL`] before the next waiter asks; the last `WAITER_TTL` is the peer's own next ask.
/// Nothing in it counts hostile identities: a stranger's turns are one per address range, a proven identity's turn is one in [`MAX_NO_PROGRESS_GRANTS`] ahead of a
/// due dialed peer at most, and a fair turn cannot be pre-empted (a fair turn also resets the no-progress count, so the cap serves a dialed peer once per
/// `MAX_NO_PROGRESS_GRANTS` further grants that moved no tip, and the class order holds in between; the age rule alone gives the bound). (With no tip moved the cap serves it sooner: after `MAX_NO_PROGRESS_GRANTS` grants.)
/// **What it assumes, stated:** (a) the peer asks at least once per [`WAITER_TTL`] and stays connected and heavier (a peer that goes quiet, is skipped or is boxed leaves
/// the table and starts again); (b) `dialled` is the number of peers THIS NODE dialed (its outbound pool and `force_sync_peers`: the node's own choice, never a free
/// identity), at most [`MAX_DIALLED_WAITERS`] for [`DIALLED_GRANT_BOUND`]; (c) `turn` is the longest hold of one grant, [`MAX_TURN`] in the worst case, which is a
/// sync that keeps delivering verified work. For holders that deliver no whole block the turn is `ZERO_WORK_LIMIT` or the pace line's cut.
pub const fn dialled_grant_bound(dialled: u32, turn: Duration) -> Duration {
    Duration::from_secs(DIALLED_PERIOD.as_secs() + (dialled as u64) * (turn.as_secs() + WAITER_TTL.as_secs()) + WAITER_TTL.as_secs())
}

/// The stated bound for [`MAX_DIALLED_WAITERS`] dialed peers and holds of [`MAX_TURN`]. The wire leg and Story 20.26's document read this one.
pub const DIALLED_GRANT_BOUND: Duration = dialled_grant_bound(MAX_DIALLED_WAITERS, MAX_TURN);

/// The most address ranges whose last stranger turn is remembered.
const MAX_RANGES_TRACKED: usize = 1_024;

/// The most waiters kept (I-10; the node's own connection limits bound them far below this).
const MAX_WAITERS: usize = 1_024;

/// The most peers the `NotHeavier` box holds (the same bound as the proven ledger).
pub const NOT_HEAVIER_TRACKED: usize = 1_024;

/// Who is asking, best last (derived order).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    /// **Story 20.19 (E15): a NEW inbound stranger of an address range that earned a penalty** (`agc_range_penalty`): behind every other stranger, served all the same.
    Penalised,
    Inbound,
    Dialed,
    Proven,
}

/// A bounded box of peers whose claims read `NotHeavier` until a time (D-216: for `ban_period`). It is not a ban.
pub struct NotHeavierBox {
    capacity: usize,
    until: Mutex<HashMap<Vec<u8>, Held>>,
}

/// One box: when it ends, and whether a restart keeps it.
#[derive(Clone, Copy)]
struct Held {
    until: Instant,
    kept: bool,
}

impl NotHeavierBox {
    pub fn new() -> Self {
        Self::with_capacity(NOT_HEAVIER_TRACKED)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self { capacity: capacity.clamp(1, NOT_HEAVIER_TRACKED), until: Mutex::new(HashMap::new()) }
    }

    pub fn insert(&self, peer: &[u8], until: Instant, now: Instant) {
        self.put(peer, Held { until, kept: true }, now);
    }

    /// Box a peer whose branch cannot be taken from THIS node's chain. It says nothing against the peer, and it is wrong as soon as
    /// the chain is another one, so it is never written to disk: a repair and a resync both restart the node, and the peer set
    /// aside is then the very one to ask. A longer box the peer has for its own conduct stands.
    pub fn set_aside(&self, peer: &[u8], until: Instant, now: Instant) {
        let earned = self.until.lock().unwrap_or_else(|e| e.into_inner()).get(peer).is_some_and(|h| h.kept && h.until >= until);
        if !earned {
            self.put(peer, Held { until, kept: false }, now);
        }
    }

    fn put(&self, peer: &[u8], held: Held, now: Instant) {
        let mut m = self.until.lock().unwrap_or_else(|e| e.into_inner());
        m.retain(|_, h| h.until > now);
        if m.len() >= self.capacity && !m.contains_key(peer) {
            // full of live entries: the one that expires soonest (the oldest) goes
            if let Some(k) = m.iter().min_by_key(|(_, h)| h.until).map(|(k, _)| k.clone()) {
                m.remove(&k);
            }
        }
        m.insert(peer.to_vec(), held);
    }

    /// **Story 20.13 (E10): a boxed peer is released on proof** (verified work, or an applied block). Nothing happens to a peer that is not boxed.
    pub fn release(&self, peer: &[u8]) {
        self.until.lock().unwrap_or_else(|e| e.into_inner()).remove(peer);
    }

    pub fn is_boxed(&self, peer: &[u8], now: Instant) -> bool {
        self.until.lock().unwrap_or_else(|e| e.into_inner()).get(peer).is_some_and(|h| h.until > now)
    }

    pub fn len(&self) -> usize {
        self.until.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// **Story 20.14 (E14): what a restart must keep.** Every live box and the time it has left, but not a peer only
    /// [`set_aside`](Self::set_aside).
    pub fn snapshot(&self) -> Vec<(Vec<u8>, Duration)> {
        let now = Instant::now();
        let m = self.until.lock().unwrap_or_else(|e| e.into_inner());
        m.iter().filter(|(_, h)| h.kept && h.until > now).map(|(k, h)| (k.clone(), h.until - now)).collect()
    }

    /// **Story 20.14:** put a box back with `remaining` time left (nothing left is nothing restored; only a node id is boxed). Bounded as `insert`
    /// is. Returns whether the box is held afterwards (when the table is full of boxes that end later, this one is the one that goes).
    pub fn restore(&self, peer: &[u8], remaining: Duration) -> bool {
        if remaining.is_zero() || peer.len() != tari_comms::peer_manager::NodeId::byte_size() {
            return false;
        }
        let now = Instant::now();
        let Some(until) = now.checked_add(remaining) else { return false };
        self.insert(peer, until, now);
        self.is_boxed(peer, now)
    }
}

impl crate::agc_standing::StandingTable for NotHeavierBox {
    fn cap(&self) -> usize {
        NOT_HEAVIER_TRACKED
    }

    fn longest(&self) -> Duration {
        tari_core::agc_service::ban_policy::MAX_BAN_PERIOD
    }

    fn snapshot(&self) -> Vec<(Vec<u8>, Duration)> {
        NotHeavierBox::snapshot(self)
    }

    fn restore(&self, peer: &[u8], remaining: Duration) -> bool {
        NotHeavierBox::restore(self, peer, remaining)
    }
}

impl Default for NotHeavierBox {
    fn default() -> Self {
        Self::new()
    }
}

/// What the gate and the syncs under it share.
pub struct Shared {
    pub proven: Arc<ProvenLedger>,
    pub boxed: Arc<NotHeavierBox>,
    /// Story 20.19: the penalties by address range, read for a NEW inbound stranger only.
    pub ranges: Arc<crate::agc_range_penalty::RangePenalties>,
    /// What the sync under this gate still has to bring, read by the block push.
    pub catch_up: Arc<CatchUp>,
}

/// What a sync holding the gate carries: the verified-progress counter the synchronizer fills, and the signal that takes the gate away.
#[derive(Clone)]
pub struct Lease {
    pub progress: Arc<AtomicU64>,
    pub cancel: Arc<Notify>,
    pub shared: Arc<Shared>,
    /// Story 20.10: set by the sync when it applied a block, so its grant moved the tip. The gate counts the grants that did not.
    pub moved_tip: Arc<AtomicBool>,
    /// Story 20.11: what the sync tells the gate about itself: the blocks it declares (from the fork found) and its two pace lanes.
    pub lanes: Arc<SyncLanes>,
}

impl Lease {
    /// A lease under no gate (tests, and a caller that has no gate): nothing pre-empts it.
    pub fn detached() -> Self {
        Self {
            progress: Arc::new(AtomicU64::new(0)),
            cancel: Arc::new(Notify::new()),
            shared: Arc::new(Shared {
                proven: Arc::new(ProvenLedger::new()),
                boxed: Arc::new(NotHeavierBox::new()),
                ranges: Arc::new(crate::agc_range_penalty::RangePenalties::new()),
                catch_up: Arc::default(),
            }),
            moved_tip: Arc::new(AtomicBool::new(false)),
            lanes: Arc::new(SyncLanes::new()),
        }
    }

    /// Story 20.10: this grant moved the tip (a block it delivered was applied).
    pub fn note_tip_moved(&self) {
        self.moved_tip.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// The verified steps so far; `0` once the gate was taken from this sync (a pre-empted holder never counts as having done work).
    pub fn verified(&self) -> u64 {
        let v = self.progress.load(std::sync::atomic::Ordering::SeqCst);
        if v & PREEMPTED_FLAG != 0 {
            0
        } else {
            v
        }
    }

    /// **Story 18.8 (DW-603): take the gate from this holder, atomically.** One compare-and-swap of the progress counter from zero to [`PREEMPTED_FLAG`]: it succeeds
    /// only while NOTHING was verified, and from then on the sync sees the flag and starts no chain-changing driver call. A holder that verified a step between a
    /// caller's look and this call makes the swap fail: it keeps the gate. There is no moment at which the check is stale.
    pub fn try_preempt(&self) -> bool {
        self.progress.compare_exchange(0, PREEMPTED_FLAG, std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst).is_ok()
    }
}

struct Holder {
    generation: u64,
    class: Class,
    /// Story 20.10: granted as a fair turn (the oldest dialed waiter's), which no proven peer pre-empts.
    fair: bool,
    lease: Lease,
}

struct Waiter {
    class: Class,
    /// Did this node dial the peer (or name it in `force_sync_peers`)? A proven peer is a class and may or may not be one.
    dialled: bool,
    /// An inbound stranger's address range; `None` for a source with no range.
    range: Option<PoolAddressGroup>,
    /// Arrival order, fixed while the peer keeps asking: ties are broken by it and never by a claim.
    seq: u64,
    first_seen: Instant,
    last_seen: Instant,
}

#[derive(Default)]
struct State {
    holder: Option<Holder>,
    waiters: HashMap<Vec<u8>, Waiter>,
    generation: u64,
    next_seq: u64,
    /// Consecutive grants that ended without moving the tip.
    no_progress_run: u32,
    /// The seed whose fair turn comes at once, until it has had it.
    early: Option<Vec<u8>>,
    /// The last turn a stranger of each address range took: when, and the place in the queue the range was given for it.
    stranger_turns: HashMap<PoolAddressGroup, (Instant, u64)>,
}

/// The sync gate.
pub struct SyncGate {
    state: Mutex<State>,
    shared: Arc<Shared>,
}

/// Holds the gate until dropped. Dropping a ticket whose gate was taken from it (pre-emption) releases nothing.
pub struct GateTicket {
    gate: Arc<SyncGate>,
    generation: u64,
    lease: Lease,
}

impl GateTicket {
    pub fn lease(&self) -> &Lease {
        &self.lease
    }
}

impl Drop for GateTicket {
    fn drop(&mut self) {
        let mut s = self.gate.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.holder.as_ref().is_some_and(|h| h.generation == self.generation) {
            s.holder = None;
            // Story 20.10: a grant that did not move the tip counts toward the cap; one that did resets it. A gate taken from this sync (pre-emption) counts nothing.
            s.no_progress_run = if self.lease.moved_tip.load(std::sync::atomic::Ordering::SeqCst) { 0 } else { s.no_progress_run.saturating_add(1) };
        }
    }
}

pub enum Admit {
    Granted(GateTicket),
    Busy,
}

impl SyncGate {
    pub fn new(proven: Arc<ProvenLedger>) -> Arc<Self> {
        Self::with_box(proven, Arc::new(NotHeavierBox::new()))
    }

    /// Story 20.14: a gate over a box the node keeps across a restart (`agc_standing`).
    pub fn with_box(proven: Arc<ProvenLedger>, boxed: Arc<NotHeavierBox>) -> Arc<Self> {
        Self::with_tables(proven, boxed, Arc::new(crate::agc_range_penalty::RangePenalties::new()))
    }

    /// Story 20.19: a gate over the three tables the node keeps across a restart, the penalties by address range among them.
    pub fn with_tables(proven: Arc<ProvenLedger>, boxed: Arc<NotHeavierBox>, ranges: Arc<crate::agc_range_penalty::RangePenalties>) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State::default()),
            shared: Arc::new(Shared { proven, boxed, ranges, catch_up: Arc::default() }),
        })
    }

    pub fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }

    /// The class of `peer`: proven first, then dialed (by this node, or named by `force_sync_peers`), else an inbound stranger.
    pub fn class_of(&self, peer: &NodeId, dialed: bool) -> Class {
        if self.shared.proven.contains(peer.as_bytes()) {
            Class::Proven
        } else if dialed {
            Class::Dialed
        } else {
            Class::Inbound
        }
    }

    /// **Story 20.19 (E15): [`class_of`](Self::class_of), and a NEW inbound stranger whose address range holds a penalty is the lowest class.** The order is the point:
    /// proven first, then dialled (this node's own dial, `force_sync_peers`, a pin), and only a peer that is neither is read against its range, so the penalty is
    /// never aimed at a neighbour this node trusts. It lowers a place in the queue and refuses nothing.
    pub fn class_of_in(&self, peer: &NodeId, dialed: bool, range: Option<tari_comms::connection_manager::PoolAddressGroup>, now: Instant) -> Class {
        match self.class_of(peer, dialed) {
            Class::Inbound if self.shared.ranges.is_penalised(range, now) => Class::Penalised,
            c => c,
        }
    }

    /// Is `peer`'s claim read as `NotHeavier` now (it lost the gate with no verified work)?
    pub fn is_boxed(&self, peer: &NodeId, now: Instant) -> bool {
        self.shared.boxed.is_boxed(peer.as_bytes(), now)
    }

    /// `peer` (of `class`) asks for the gate; the claim is not used (Story 20.10: it is free, and it never orders anyone). See [`Self::request_in`]; this form
    /// has no address range (a stranger is not rate-limited by range) and reads every class but `Inbound` as dialed.
    #[cfg(test)]
    pub fn request(self: &Arc<Self>, peer: &NodeId, class: Class, _claim: u128, now: Instant) -> Admit {
        self.request_in(peer, class, class != Class::Inbound, None, now)
    }

    /// `seed` is served first, once: this node has just dialled it because the peers that wait here refused us what we need. It still has to ask, and
    /// until it does, or after it has gone, the others are served as before.
    pub fn serve_next(&self, seed: &NodeId) {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).early = Some(seed.as_bytes().to_vec());
    }

    /// Takes back what [`serve_next`](Self::serve_next) gave `seed`, if it was not used.
    pub fn serve_in_turn(&self, seed: &NodeId) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.early.as_deref() == Some(seed.as_bytes()) {
            s.early = None;
        }
    }

    /// `peer` of `class` asks for the gate. `dialled`: this node dialed it, or `force_sync_peers` names it. `range`: an inbound stranger's address range.
    /// It is granted when the gate is free and `peer` is the best waiter, or by pre-emption (see the module comment); otherwise `Busy`, and the peer asks again next tick.
    /// **The best waiter** is the seed of [`serve_next`](Self::serve_next) if it waits, else the oldest dialed waiter when its turn is fair (it has waited [`DIALLED_PERIOD`], or [`MAX_NO_PROGRESS_GRANTS`] grants in a row moved no
    /// tip), else the best class, and within a class the earliest arrival; a range of strangers that had a turn counts as arriving at that turn; a stranger whose range took a turn within [`STRANGER_RANGE_INTERVAL`] is not a candidate.
    pub fn request_in(self: &Arc<Self>, peer: &NodeId, class: Class, dialled: bool, range: Option<PoolAddressGroup>, now: Instant) -> Admit {
        let key = peer.as_bytes();
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.waiters.retain(|_, w| now.saturating_duration_since(w.last_seen) <= WAITER_TTL);
        if !s.waiters.contains_key(key) && s.waiters.len() >= MAX_WAITERS {
            // Story 18.8 (DW-604): a full table of strangers must not refuse a better claimant. The lowest class, newest waiter goes for a strictly better newcomer;
            // an equal or lower class is refused, as before, so the table never grows.
            let victim = s.waiters.iter().min_by_key(|(_, w)| (w.class, std::cmp::Reverse(w.first_seen))).map(|(k, w)| (k.clone(), w.class));
            match victim {
                Some((k, c)) if c < class => {
                    s.waiters.remove(&k);
                },
                _ => return Admit::Busy,
            }
        }
        // a peer that was an inbound stranger and is now dialed starts its wait as a dialed peer: it does not carry the arrival it earned as a stranger
        if dialled && s.waiters.get(key).is_some_and(|w| !w.dialled) {
            s.waiters.remove(key);
        }
        if !s.waiters.contains_key(key) {
            let seq = s.next_seq;
            s.next_seq += 1;
            s.waiters.insert(key.to_vec(), Waiter { class, dialled, range, seq, first_seen: now, last_seen: now });
        }
        let w = s.waiters.get_mut(key).expect("inserted above");
        w.class = class;
        w.dialled = dialled;
        w.range = range;
        w.last_seen = now;
        let first_seen = w.first_seen;

        let mut fair = false;
        // Pre-emption: a proven peer, before the holder's first verified header, over a holder that is not proven itself (and not on a fair turn).
        if let Some(h) = s.holder.take() {
            // Story 18.8 (DW-603): the check and the taking are ONE atomic step (`try_preempt`), never a look at `verified()` and a cancel after it.
            let may = class == Class::Proven && h.class != Class::Proven && !h.fair && h.lease.try_preempt();
            if !may {
                s.holder = Some(h);
                return Admit::Busy;
            }
            h.lease.cancel.notify_one();
        } else {
            // Story 20.10: the fair turn, then the class order by arrival.
            let early_key = s.early.clone().filter(|k| s.waiters.get(k).is_some_and(|w| w.dialled));
            let fair_key = early_key.or_else(|| s
                .waiters
                .iter()
                .filter(|(_, w)| w.dialled)
                .min_by_key(|(_, w)| w.seq)
                .filter(|(_, w)| s.no_progress_run >= MAX_NO_PROGRESS_GRANTS || now.saturating_duration_since(w.first_seen) >= DIALLED_PERIOD)
                .map(|(k, _)| k.clone()));
            fair = fair_key.is_some();
            let best = fair_key.or_else(|| {
                s.waiters
                    .iter()
                    .filter(|(_, w)| {
                        w.class > Class::Inbound
                            || w.range.is_none_or(|r| s.stranger_turns.get(&r).is_none_or(|(t, _)| now.saturating_duration_since(*t) >= STRANGER_RANGE_INTERVAL))
                    })
                    .max_by_key(|(_, w)| {
                        // A range that had a turn queues again from that turn, with all its identities: each other range passes a waiting
                        // stranger at most once, however many identities it brought before
                        let turn = w.range.filter(|_| w.class <= Class::Inbound).and_then(|r| s.stranger_turns.get(&r)).map_or(0, |(_, seq)| *seq);
                        (w.class, std::cmp::Reverse(w.seq.max(turn)), std::cmp::Reverse(w.seq))
                    })
                    .map(|(k, _)| k.clone())
            });
            if best.as_deref() != Some(key) {
                return Admit::Busy;
            }
            if class <= Class::Inbound && now.saturating_duration_since(first_seen) < STRANGER_SEASONING {
                return Admit::Busy;
            }
        }
        s.waiters.remove(key);
        if s.early.as_deref() == Some(key) {
            s.early = None;
        }
        if fair {
            // the fair turn spends the cap: the count starts again, so a proven peer is not shut out by a run that has already been answered
            s.no_progress_run = 0;
        }
        if class <= Class::Inbound {
            if let Some(r) = range {
                if s.stranger_turns.len() >= MAX_RANGES_TRACKED && !s.stranger_turns.contains_key(&r) {
                    s.stranger_turns.retain(|_, (t, _)| now.saturating_duration_since(*t) < STRANGER_RANGE_INTERVAL);
                    if s.stranger_turns.len() >= MAX_RANGES_TRACKED {
                        if let Some(oldest) = s.stranger_turns.iter().min_by_key(|(_, (t, _))| *t).map(|(k, _)| *k) {
                            s.stranger_turns.remove(&oldest);
                        }
                    }
                }
                let seq = s.next_seq;
                s.next_seq += 1;
                s.stranger_turns.insert(r, (now, seq));
            }
        }
        s.generation += 1;
        let generation = s.generation;
        let lease = Lease {
            progress: Arc::new(AtomicU64::new(0)),
            cancel: Arc::new(Notify::new()),
            shared: self.shared.clone(),
            moved_tip: Arc::new(AtomicBool::new(false)),
            lanes: Arc::new(SyncLanes::new()),
        };
        s.holder = Some(Holder { generation, class, fair, lease: lease.clone() });
        drop(s);
        Admit::Granted(GateTicket { gate: self.clone(), generation, lease })
    }

    /// **Story 18.8 (DW-604): `peer` is no longer a claimant** (its claim is not heavier, it is boxed or not followed): it stops outranking a live peer for a free gate.
    pub fn forget(&self, peer: &NodeId) {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).waiters.remove(peer.as_bytes());
    }

    /// **Story 18.8 (DW-604): the waiters of peers that are gone are dropped.** Called each poll with the node ids now connected: a waiter that disconnected does not hold
    /// the place of a live one, nor refuse a free gate to it, for `WAITER_TTL`.
    pub fn retain_connected(&self, connected: &std::collections::HashSet<NodeId>) {
        let live: std::collections::HashSet<&[u8]> = connected.iter().map(|n| n.as_bytes()).collect();
        self.state.lock().unwrap_or_else(|e| e.into_inner()).waiters.retain(|k, _| live.contains(k.as_slice()));
    }

    /// Waiters kept now (tests).
    pub fn waiting(&self) -> usize {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).waiters.len()
    }

    /// Is any sync holding the gate?
    pub fn is_held(&self) -> bool {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).holder.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(i: u32) -> NodeId {
        let mut b = [0u8; NodeId::byte_size()];
        b[..4].copy_from_slice(&i.to_le_bytes());
        NodeId::try_from(b.as_slice()).unwrap()
    }

    fn gate() -> Arc<SyncGate> {
        SyncGate::new(Arc::new(ProvenLedger::new()))
    }

    /// Twelve peers that prune wait here, and each refuses at once when it has the gate. A seed is dialled because of it, and asks last of all at
    /// every poll. The first poll that finds it waiting serves nobody before it, whether the twelve are proven or not, and none takes its turn away.
    #[test]
    fn the_seed_dialled_for_the_old_blocks_is_served_before_the_peers_that_refused() {
        for proven in [0, 3, 12] {
            let (g, t, seed) = (gate(), Instant::now(), node(100));
            for i in 0..proven {
                g.shared().proven.record(node(i).as_bytes());
            }
            // Each poll: everyone asks; whoever is served answers only after the others have asked. Returns who was served.
            let poll = |n: u32, with_seed: bool| {
                let now = t + POLL_INTERVAL * n;
                let mut served = None;
                for p in (0..12).map(node).chain(with_seed.then(|| seed.clone())) {
                    if let Admit::Granted(ticket) = g.request_in(&p, g.class_of(&p, true), true, None, now) {
                        assert!(served.is_none(), "the turn of {:?} was taken by {p}", served.map(|(p, _)| p));
                        served = Some((p, ticket));
                    }
                }
                served.map(|(p, _)| p)
            };
            assert!(poll(0, false).is_some_and(|p| p != seed));
            g.serve_next(&seed);
            assert!(poll(1, true).is_some_and(|p| p != seed), "{proven} proven: it has not asked yet, and the gate does not stand idle for it");
            assert_eq!(poll(2, true), Some(seed.clone()), "{proven} proven");
            // One turn only: then the others come before it again
            assert!(poll(3, true).is_some_and(|p| p != seed), "{proven} proven: once for each dial");

            // Its turn is not taken away, and what was not used can be taken back
            g.serve_next(&seed);
            let now = t + POLL_INTERVAL * 4;
            let Admit::Granted(held) = g.request_in(&seed, g.class_of(&seed, true), true, None, now) else { panic!("served at once: it waits since poll 3") };
            for p in (0..12).map(node) {
                assert!(matches!(g.request_in(&p, g.class_of(&p, true), true, None, now), Admit::Busy), "{proven} proven: no pre-emption");
            }
            drop(held);
            g.serve_next(&seed);
            g.serve_in_turn(&seed);
            assert!(poll(5, true).is_some_and(|p| p != seed), "{proven} proven: taken back");
        }
    }

    #[test]
    fn the_not_heavier_box_never_exceeds_its_capacity_and_evicts_the_soonest_to_expire() {
        let t = Instant::now();
        let b = NotHeavierBox::with_capacity(2);
        b.insert(b"a", t + Duration::from_secs(10), t);
        b.insert(b"b", t + Duration::from_secs(20), t);
        b.insert(b"c", t + Duration::from_secs(30), t);
        assert_eq!(b.len(), 2);
        assert!(!b.is_boxed(b"a", t), "the entry that expires soonest is the one evicted");
        assert!(b.is_boxed(b"b", t) && b.is_boxed(b"c", t));
        // an expired entry is dropped on the next insert, so a live one is not evicted for it
        let later = t + Duration::from_secs(25);
        b.insert(b"d", t + Duration::from_secs(40), later);
        assert_eq!(b.len(), 2);
        assert!(b.is_boxed(b"c", later) && b.is_boxed(b"d", later));
        // the real bound is never above NOT_HEAVIER_TRACKED
        assert_eq!(NotHeavierBox::with_capacity(usize::MAX).capacity, NOT_HEAVIER_TRACKED);
    }

    /// A peer set aside is boxed like any other, is not in what a restart keeps, and does not shorten or hide a box it earned.
    #[test]
    fn a_peer_set_aside_is_boxed_and_not_kept_and_an_earned_box_stands() {
        let (b, now) = (NotHeavierBox::new(), Instant::now());
        let (aside, earned) = (vec![1u8; NodeId::byte_size()], vec![2u8; NodeId::byte_size()]);
        let (short, long) = (now + Duration::from_secs(240), now + Duration::from_secs(7_200));
        b.set_aside(&aside, short, now);
        b.insert(&earned, long, now);
        b.set_aside(&earned, short, now);
        assert!(b.is_boxed(&aside, now) && !b.is_boxed(&aside, short));
        assert!(b.is_boxed(&earned, short), "the longer box stands");
        assert_eq!(b.snapshot().into_iter().map(|(k, _)| k).collect::<Vec<_>>(), vec![earned]);
        // the other way round: conduct after a set-aside is kept
        b.insert(&aside, long, now);
        assert_eq!(b.snapshot().len(), 2);
    }

    /// Story 20.13 (E10): a waiter on a slow link keeps its place across a poll cycle much longer than 6 s (here 25 s, inside `WAITER_TTL`): a later arrival that polls
    /// every `POLL_INTERVAL` never passes it. A boxed peer is released by `NotHeavierBox::release`, and releasing one that is not boxed does nothing.
    #[test]
    fn story_20_13_a_slow_waiter_keeps_its_seniority_across_a_long_poll_cycle() {
        assert!(Duration::from_secs(25) < WAITER_TTL);
        let g = gate();
        let t = Instant::now();
        let Admit::Granted(holder) = g.request(&node(0), Class::Dialed, 1, t) else { panic!("a free gate is granted to a dialed peer") };
        assert!(matches!(g.request(&node(1), Class::Dialed, 1, t), Admit::Busy), "the slow peer arrives first");
        let mut holder = Some(holder);
        let mut at = t + Duration::from_secs(1);
        let mut slow_asked = t;
        let mut granted_to = None;
        while at < t + Duration::from_secs(120) {
            if at >= t + Duration::from_secs(60) {
                holder = None; // the holder's sync ends
            }
            let _ = &holder;
            if at.duration_since(slow_asked) >= Duration::from_secs(25) {
                slow_asked = at;
                if let Admit::Granted(g1) = g.request(&node(1), Class::Dialed, 1, at) {
                    granted_to = Some(1);
                    drop(g1);
                    break;
                }
            }
            if let Admit::Granted(g2) = g.request(&node(2), Class::Dialed, 1, at) {
                granted_to = Some(2);
                drop(g2);
                break;
            }
            at += POLL_INTERVAL;
        }
        assert_eq!(granted_to, Some(1), "the earlier arrival is served first, though it polls once in 25 s");
    }

    #[test]
    fn story_20_13_the_box_releases_a_peer_and_nothing_else() {
        let t = Instant::now();
        let b = NotHeavierBox::new();
        b.insert(b"a", t + Duration::from_secs(100), t);
        b.insert(b"b", t + Duration::from_secs(100), t);
        b.release(b"a");
        b.release(b"never boxed");
        assert!(!b.is_boxed(b"a", t) && b.is_boxed(b"b", t));
    }

    #[test]
    fn a_waiter_not_heard_from_for_the_ttl_stops_outranking_a_live_peer() {
        let g = gate();
        let t = Instant::now();
        let Admit::Granted(holder) = g.request(&node(0), Class::Dialed, 1, t) else { panic!("a free gate is granted to a dialed peer") };
        // A waits behind the holder, then goes silent (disconnected)
        assert!(matches!(g.request(&node(1), Class::Dialed, 1, t), Admit::Busy));
        drop(holder);
        let later = t + WAITER_TTL + Duration::from_secs(1);
        // B asks later: A is forgotten, so B (not A, which arrived first) takes the free gate
        assert!(matches!(g.request(&node(2), Class::Dialed, 1, later), Admit::Granted(_)));
    }

    #[test]
    fn the_waiter_table_never_exceeds_its_bound() {
        let g = gate();
        let t = Instant::now();
        let Admit::Granted(_holder) = g.request(&node(0), Class::Dialed, 1, t) else { panic!("a free gate is granted") };
        for i in 1..=MAX_WAITERS as u32 {
            assert!(matches!(g.request(&node(i), Class::Inbound, 1, t), Admit::Busy));
        }
        assert_eq!(g.state.lock().unwrap().waiters.len(), MAX_WAITERS);
        // one over, of the same class: refused without growing the table
        assert!(matches!(g.request(&node(MAX_WAITERS as u32 + 1), Class::Inbound, 1, t), Admit::Busy));
        assert_eq!(g.state.lock().unwrap().waiters.len(), MAX_WAITERS);
        // Story 18.8: a DIALED newcomer takes the place of the newest stranger, and the table still does not grow
        assert!(matches!(g.request(&node(MAX_WAITERS as u32 + 2), Class::Dialed, 1, t), Admit::Busy), "the holder is dialed too: the newcomer waits");
        assert_eq!(g.state.lock().unwrap().waiters.len(), MAX_WAITERS);
        assert!(g.state.lock().unwrap().waiters.contains_key(node(MAX_WAITERS as u32 + 2).as_bytes()), "listed, in place of a stranger");
    }

    // ---- Story 18.8 (D-828): DW-603, DW-604 -------------------------------------------------------------------------------------------------------

    /// G3 (DW-603). The check and the taking are one atomic step. (a) A proven peer takes the gate from a holder that has verified nothing, and the old holder's
    /// driver then counts a step it had in flight: that step must NOT make the pre-empted sync look like one that did work (the old code read it as verified, so the
    /// pre-empted peer was credited `proven`, and the synchronizer, seeing a counter above zero, went on to apply). (b) A holder that verified first is never pre-empted.
    /// (c) The same race run for real across threads: for every interleaving either the pre-emption was granted and the holder reads zero, or it was refused and the
    /// holder keeps its step. Never both, never neither.
    #[test]
    fn a_proven_peer_cannot_pre_empt_between_the_check_and_the_use() {
        // (a) the order that was the bug: taken first, counted after
        let g = gate();
        let t = Instant::now();
        g.shared().proven.record(node(2).as_bytes());
        let Admit::Granted(holder) = g.request(&node(1), Class::Dialed, 1, t) else { panic!("free gate") };
        let lease = holder.lease().clone();
        let class = g.class_of(&node(2), false);
        let Admit::Granted(_new) = g.request(&node(2), class, 1, t) else { panic!("a proven peer takes the gate from a holder that has verified nothing") };
        lease.progress.fetch_add(1, std::sync::atomic::Ordering::SeqCst); // the old holder's in-flight step lands after the taking
        assert_eq!(lease.verified(), 0, "a pre-empted holder never counts as having done work");
        assert!(tari_core::base_node::sync::agc_sync::preempted(&lease.progress), "and its sync sees the flag, so it starts no chain-changing call");
        // (b) counted first, taken after: refused
        let g = gate();
        g.shared().proven.record(node(2).as_bytes());
        let Admit::Granted(holder) = g.request(&node(1), Class::Dialed, 1, t) else { panic!("free gate") };
        holder.lease().progress.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let class = g.class_of(&node(2), false);
        assert!(matches!(g.request(&node(2), class, 1, t), Admit::Busy));
        assert_eq!(holder.lease().verified(), 1);
        assert!(!tari_core::base_node::sync::agc_sync::preempted(&holder.lease().progress));
        // (c) the race, for real
        for _ in 0..300 {
            let g = gate();
            g.shared().proven.record(node(2).as_bytes());
            let Admit::Granted(holder) = g.request(&node(1), Class::Dialed, 1, t) else { panic!("free gate") };
            let progress = holder.lease().progress.clone();
            let counter = std::thread::spawn(move || progress.fetch_add(1, std::sync::atomic::Ordering::SeqCst));
            let class = g.class_of(&node(2), false);
            let granted = matches!(g.request(&node(2), class, 1, t), Admit::Granted(_));
            counter.join().unwrap();
            let verified = holder.lease().verified();
            assert!(granted == (verified == 0), "granted {granted} while the old holder reads {verified} verified steps");
        }
    }

    /// G4 (DW-604), the gone. Waiter A (the heavier claim, so it wins a tie) waits behind a holder and then disconnects; B (lighter) asks at the same instant the gate
    /// is free. The old code kept A until `WAITER_TTL` and refused B; now the poll drops A the moment it is not connected. Control: with A connected B waits behind it.
    #[test]
    fn ghost_waiters_are_dropped() {
        let t = Instant::now();
        let setup = || {
            let g = gate();
            let Admit::Granted(holder) = g.request(&node(0), Class::Dialed, 1, t) else { panic!("free gate") };
            assert!(matches!(g.request(&node(1), Class::Dialed, 10, t), Admit::Busy));
            drop(holder);
            g
        };
        // control: A is still connected, and keeps its place ahead of B
        let g = setup();
        g.retain_connected(&[node(1), node(2)].into_iter().collect());
        assert!(matches!(g.request(&node(2), Class::Dialed, 1, t), Admit::Busy), "a live A is ahead of B");
        // the attack: A is gone
        let g = setup();
        g.retain_connected(&[node(2)].into_iter().collect());
        assert_eq!(g.waiting(), 0);
        assert!(matches!(g.request(&node(2), Class::Dialed, 1, t), Admit::Granted(_)), "a free gate is not refused to a live peer for WAITER_TTL");
    }

    /// G4, the skipped and the boxed: a waiter whose next poll says "not heavier" (skipped) or whose claims read NotHeavier (boxed) leaves the table through `decide`.
    #[test]
    fn ghost_waiters_are_dropped_when_skipped_or_boxed() {
        use crate::agc_peer_sync::{decide, Decision, Verdict};
        use tari_core::base_node::sync::agc_sync::AgcTipClaim;
        use tari_common_types::types::FixedHash;
        use tari_core::chain_storage::chain_model_driver::DrivenTip;
        let g = gate();
        let none = std::collections::HashSet::new();
        let t = Instant::now();
        let ours = Some((DrivenTip { height: 10, hash: FixedHash::from([1; 32]) }, Some(100u128)));
        let claim = |w: u128| Some(AgcTipClaim { height: 10, hash: FixedHash::from([2; 32]), work: Some(w), pruned_below: None, floor_advertised: true });
        let Admit::Granted(_holder) = g.request(&node(0), Class::Dialed, 1, t) else { panic!("free gate") };
        // A waits with a heavier claim, then its claim is no longer heavier: skipped, and gone from the table
        assert!(matches!(decide(&none, &node(1), true, &claim(500), &ours, &g, t), Decision::GateBusy));
        assert_eq!(g.waiting(), 1);
        assert!(matches!(decide(&none, &node(1), true, &claim(50), &ours, &g, t), Decision::Skip(Verdict::NotHeavier)));
        assert_eq!(g.waiting(), 0, "a skipped peer is not a waiter");
        // B waits, is then boxed: gone
        assert!(matches!(decide(&none, &node(2), true, &claim(500), &ours, &g, t), Decision::GateBusy));
        g.shared().boxed.insert(node(2).as_bytes(), t + Duration::from_secs(3600), t);
        assert!(matches!(decide(&none, &node(2), true, &claim(500), &ours, &g, t), Decision::Skip(Verdict::NotHeavier)));
        assert_eq!(g.waiting(), 0, "a boxed peer is not a waiter");
    }

    /// G5 (DW-604). A table full of strangers does not refuse a dialed or a proven peer: it is LISTED (the newest stranger loses its place) and is granted the gate in class
    /// order when the holder ends. Control: the same newcomer on a table with room.
    #[test]
    fn a_full_waiter_table_of_strangers_still_serves_a_dialed_or_proven_peer() {
        let t = Instant::now();
        for newcomer in [Class::Dialed, Class::Proven] {
            let g = gate();
            let Admit::Granted(holder) = g.request(&node(0), Class::Proven, 1, t) else { panic!("free gate") };
            // control: with room, the newcomer is listed
            assert!(matches!(g.request(&node(5_000), newcomer, 1, t), Admit::Busy));
            assert!(g.state.lock().unwrap().waiters.contains_key(node(5_000).as_bytes()));
            g.forget(&node(5_000));
            // the table is full of strangers
            for i in 1..=MAX_WAITERS as u32 {
                assert!(matches!(g.request(&node(i), Class::Inbound, u128::MAX, t), Admit::Busy));
            }
            assert_eq!(g.waiting(), MAX_WAITERS);
            assert!(matches!(g.request(&node(5_001), newcomer, 1, t), Admit::Busy), "the gate is held");
            assert!(g.state.lock().unwrap().waiters.contains_key(node(5_001).as_bytes()), "{newcomer:?}: listed, not refused");
            assert_eq!(g.waiting(), MAX_WAITERS, "and the table did not grow");
            // the holder ends; the newcomer, not a stranger with the heavier claim, is granted next
            drop(holder);
            let later = t + POLL_INTERVAL;
            assert!(matches!(g.request(&node(5_001), newcomer, 1, later), Admit::Granted(_)), "{newcomer:?} is served ahead of the strangers");
        }
    }

    // ---- Story 16.36 (D-823): B5, the sync gate, with the honest control in the same function ------------------------------------------------

    /// One run on simulated time. `strangers` inbound identities (MAX_WAITERS + 1 when attacking: one more than the table holds) each ask every
    /// `POLL_INTERVAL`, BEFORE the honest peer in every tick; a stranger granted the gate sits on it with no verified work until `ZERO_WORK_LIMIT`, when it
    /// loses it (as `sync_and_report` makes it). The honest peer is a DIALED peer that first asks at `arrives` and every tick after. Returns the time from
    /// its first ask to its grant, or `None` if it was not granted within `horizon`.
    fn gate_run(strangers: u32, arrives: Duration, horizon: Duration) -> Option<Duration> {
        let g = gate();
        let t0 = Instant::now();
        let honest = node(u32::MAX);
        let mut holder: Option<(GateTicket, Duration)> = None;
        let mut at = Duration::ZERO;
        while at <= arrives + horizon {
            let now = t0 + at;
            if holder.as_ref().is_some_and(|(_, since)| at >= *since + ZERO_WORK_LIMIT) {
                holder = None;
            }
            for i in 0..strangers {
                if let Admit::Granted(t) = g.request(&node(i), Class::Inbound, u128::MAX, now) {
                    holder = Some((t, at));
                }
            }
            if at >= arrives {
                if let Admit::Granted(_ticket) = g.request(&honest, Class::Dialed, 1, now) {
                    return Some(at - arrives);
                }
            }
            at += POLL_INTERVAL;
        }
        None
    }

    /// B5. Bound (derived): a dialed peer that arrives later (its claim is the LIGHTER one, 1 against the strangers' `u128::MAX`, so the class order alone must carry it) is granted the gate within `ZERO_WORK_LIMIT` plus two `POLL_INTERVAL`s of
    /// its first ask (the holder loses the gate at the limit, and the class order puts a dialed peer ahead of any stranger at the next two polls).
    /// Control: no strangers, the free gate is granted at the first ask. Attacker: `MAX_WAITERS + 1` strangers polling every tick. PREDICTED RED: `request` refuses a new key
    /// once the waiter table is full, whatever its class, so the dialed peer is never even listed. Story 18.8 un-ignored it (DW-978, the same defect as DW-604).
    #[test]
    fn story_16_36_b5_stranger_polls_filling_the_waiter_table_never_keep_a_dialed_peer_from_the_gate() {
        let bound = ZERO_WORK_LIMIT + POLL_INTERVAL * 2;
        assert_eq!(gate_run(0, Duration::from_secs(10), bound), Some(Duration::ZERO), "control: a free gate goes to the dialed peer at its first ask");
        let got = gate_run(MAX_WAITERS as u32 + 1, Duration::from_secs(10), bound * 4);
        println!("16.36 B5: with {} strangers polling every {POLL_INTERVAL:?} the dialed peer is granted after {got:?} (bound {bound:?})", MAX_WAITERS + 1);
        assert!(got.is_some_and(|d| d <= bound), "the dialed peer was granted after {got:?}; the bound is {bound:?}");
    }

    // ---- Story 20.10 (D-834, E6): a fair gate, with a stated bound -----------------------------------------------------------------------------

    /// Release the holder (dropping its ticket) after saying whether its grant moved the tip.
    fn end_grant(t: GateTicket, moved: bool) {
        if moved {
            t.lease().note_tip_moved();
        }
        drop(t);
    }

    /// E6. Two waiters of one class arrive in the same tick behind a holder; the LATER one claims the largest possible work. The gate frees: the EARLIER arrival is served,
    /// never the larger claim. (The old order took `max(claim)` within a slot.) Control: the same waiters in the other arrival order, so arrival is the whole rule.
    #[test]
    fn same_slot_tie_does_not_favour_the_larger_claim() {
        for (first, second) in [(10u32, 11u32), (11, 10)] {
            let g = gate();
            let t = Instant::now();
            let Admit::Granted(holder) = g.request(&node(0), Class::Dialed, 1, t) else { panic!("free gate") };
            let claim_of = |i: u32| if i == second { u128::MAX } else { 1 };
            assert!(matches!(g.request(&node(first), Class::Dialed, claim_of(first), t), Admit::Busy));
            assert!(matches!(g.request(&node(second), Class::Dialed, claim_of(second), t), Admit::Busy));
            drop(holder);
            let later = t + POLL_INTERVAL;
            assert!(matches!(g.request(&node(second), Class::Dialed, claim_of(second), later), Admit::Busy), "the later arrival (claim {}) does not jump the earlier one", claim_of(second));
            assert!(matches!(g.request(&node(first), Class::Dialed, claim_of(first), later), Admit::Granted(_)), "the earlier arrival is served");
        }
    }

    /// One run on simulated time, the shape of the attack: `k` PROVEN identities ask every tick, BEFORE the honest peer; each grant is held for `hold` with no verified
    /// work and then ends (`moved` says whether it moved the tip). The honest peer is a DIALED, unproven peer that first asks at `arrives`. Returns the time from its
    /// first ask to its grant, or `None` within `horizon`.
    fn chain_run(k: u32, hold: Duration, moved: bool, arrives: Duration, horizon: Duration) -> Option<Duration> {
        let g = gate();
        let t0 = Instant::now();
        let honest = node(u32::MAX);
        for i in 0..k {
            g.shared().proven.record(node(i).as_bytes());
        }
        let mut holder: Option<(GateTicket, Duration)> = None;
        let mut at = Duration::ZERO;
        while at <= arrives + horizon {
            let now = t0 + at;
            if holder.as_ref().is_some_and(|(_, since)| at >= *since + hold) {
                end_grant(holder.take().unwrap().0, moved);
            }
            for i in 0..k {
                let class = g.class_of(&node(i), false);
                if let Admit::Granted(t) = g.request_in(&node(i), class, false, None, now) {
                    holder = Some((t, at));
                }
            }
            if at >= arrives {
                let class = g.class_of(&honest, true);
                assert_eq!(class, Class::Dialed, "the honest peer is dialed and not proven");
                if let Admit::Granted(_t) = g.request_in(&honest, class, true, None, now) {
                    return Some(at - arrives);
                }
            }
            at += POLL_INTERVAL;
        }
        None
    }

    /// Two proven identities taking turns (the shape of Story 20.8's gate-chain) do not starve a dialed, unproven waiter: it is granted after at most
    /// `MAX_NO_PROGRESS_GRANTS` grants that moved no tip. Control: no hostile identity, the free gate is granted at the first ask.
    #[test]
    fn story_20_10_two_proven_identities_taking_turns_do_not_starve_a_dialled_unproven_waiter() {
        assert_eq!(chain_run(0, ZERO_WORK_LIMIT, false, Duration::from_secs(10), Duration::from_secs(60)), Some(Duration::ZERO), "control: a free gate");
        let got = chain_run(2, ZERO_WORK_LIMIT, false, Duration::from_secs(10), DIALLED_GRANT_BOUND).expect("granted");
        let cap_bound = (ZERO_WORK_LIMIT + POLL_INTERVAL * 2) * (MAX_NO_PROGRESS_GRANTS + 1);
        println!("20.10: two proven identities, the dialed peer is granted after {got:?} (cap bound {cap_bound:?})");
        assert!(got <= cap_bound, "granted after {got:?}; the cap allows {cap_bound:?}");
    }

    /// **The stated bound, whatever the number of identities.** For `k` in a range that grows by orders of magnitude, a dialed peer waiting behind `k` proven identities
    /// is granted within `dialled_grant_bound(1, ZERO_WORK_LIMIT)`; and the time does not grow with `k`.
    #[test]
    fn k_ids_cannot_chain_the_gate_past_a_stated_bound() {
        let bound = dialled_grant_bound(1, ZERO_WORK_LIMIT);
        let mut times = Vec::new();
        for k in [2u32, 8, 64, 512] {
            let got = chain_run(k, ZERO_WORK_LIMIT, false, Duration::from_secs(10), bound * 2).unwrap_or_else(|| panic!("{k} identities kept the gate from a dialed peer for {:?}", bound * 2));
            println!("20.10: k = {k}: the dialed peer is granted after {got:?} (stated bound {bound:?})");
            assert!(got <= bound, "k = {k}: granted after {got:?}, over the stated bound {bound:?}");
            times.push(got);
        }
        // and for holds as long as the ceiling allows (a holder that keeps delivering verified work, never moving the tip), the bound is the one written for that turn
        let long = dialled_grant_bound(1, MAX_TURN);
        for k in [2u32, 64] {
            let got = chain_run(k, MAX_TURN, false, Duration::from_secs(10), long * 2).expect("granted");
            assert!(got <= long, "k = {k}, holds of {MAX_TURN:?}: granted after {got:?}, over {long:?}");
        }
        let (lo, hi) = (*times.iter().min().unwrap(), *times.iter().max().unwrap());
        assert!(hi <= lo + POLL_INTERVAL * 2, "the wait does not grow with k: {times:?}");
    }

    /// A waiter's AGE counts across classes: proven identities whose grants each MOVE the tip (so the cap never fires) still let a dialed, unproven peer in once it has
    /// waited `DIALLED_PERIOD`.
    #[test]
    fn story_20_10_a_dialled_waiter_ages_across_classes() {
        let bound = dialled_grant_bound(1, ZERO_WORK_LIMIT);
        let got = chain_run(4, ZERO_WORK_LIMIT, true, Duration::from_secs(10), bound * 2).expect("granted");
        println!("20.10: grants that move the tip: the dialed peer is granted after {got:?} (period {DIALLED_PERIOD:?}, bound {bound:?})");
        assert!(got >= DIALLED_PERIOD, "with the tip moving, the age rule is what serves it: {got:?}");
        assert!(got <= bound, "{got:?} over {bound:?}");
    }

    /// A fair turn is never pre-empted: a proven peer takes the gate from a dialed holder that verified nothing, EXCEPT while that holder is on the fair turn (else the
    /// dialed peer would be served and cut at once, again and again). Control: the same holder on an ordinary turn is pre-empted.
    #[test]
    fn story_20_10_a_fair_turn_is_not_preempted() {
        let t = Instant::now();
        for fair_turn in [true, false] {
            let g = gate();
            g.shared().proven.record(node(50).as_bytes());
            if fair_turn {
                // two grants that moved no tip: the next grant is the oldest dialed waiter's, on a fair turn
                for i in [1, 2] {
                    let Admit::Granted(h) = g.request_in(&node(i), Class::Dialed, true, None, t) else { panic!("free gate") };
                    end_grant(h, false);
                }
            }
            let Admit::Granted(holder) = g.request_in(&node(3), Class::Dialed, true, None, t) else { panic!("free gate") };
            let took = matches!(g.request_in(&node(50), Class::Proven, false, None, t), Admit::Granted(_));
            assert_eq!(took, !fair_turn, "fair turn {fair_turn}: a proven peer {} the gate from a dialed holder with no verified header", if took { "took" } else { "did not take" });
            assert_eq!(holder.lease().verified() == 0 && !tari_core::base_node::sync::agc_sync::preempted(&holder.lease().progress), !took);
        }
    }

    /// A fair turn spends the cap: after it, a second dialed arrival does not jump ahead of a proven waiter until a NEW run of `MAX_NO_PROGRESS_GRANTS` grants moves no tip.
    #[test]
    fn story_20_10_a_fair_turn_resets_the_no_progress_run() {
        let t = Instant::now();
        let g = gate();
        g.shared().proven.record(node(50).as_bytes());
        // a holder that verified a header is never pre-empted; the waiters queue behind it
        let held = |g: &Arc<SyncGate>, i: u32, proven: bool| {
            let Admit::Granted(h) = g.request_in(&node(i), if proven { Class::Proven } else { Class::Dialed }, !proven, None, t) else { panic!("node {i} was to be granted") };
            h.lease().progress.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            h
        };
        let h = held(&g, 8, false);
        assert!(matches!(g.request_in(&node(2), Class::Dialed, true, None, t), Admit::Busy));
        assert!(matches!(g.request_in(&node(3), Class::Dialed, true, None, t), Admit::Busy));
        assert!(matches!(g.request_in(&node(50), Class::Proven, false, None, t), Admit::Busy));
        end_grant(h, false); // one grant that moved no tip
        let h = held(&g, 50, true); // below the cap the proven peer is first
        end_grant(h, false); // two: the cap is reached
        assert!(matches!(g.request_in(&node(50), Class::Proven, false, None, t), Admit::Busy), "at the cap the dialed waiter is first");
        let Admit::Granted(fair) = g.request_in(&node(2), Class::Dialed, true, None, t) else { panic!("the fair turn") };
        assert!(matches!(g.request_in(&node(3), Class::Dialed, true, None, t), Admit::Busy));
        assert!(matches!(g.request_in(&node(50), Class::Proven, false, None, t), Admit::Busy), "the fair holder is not pre-empted");
        end_grant(fair, false); // one grant since the fair turn: below the cap
        assert!(matches!(g.request_in(&node(3), Class::Dialed, true, None, t), Admit::Busy), "a second dialed arrival does not jump the proven waiter");
        assert!(matches!(g.request_in(&node(50), Class::Proven, false, None, t), Admit::Granted(_)), "the class order holds again");
    }

    /// The cap on consecutive grants that did not move the tip: after `MAX_NO_PROGRESS_GRANTS` of them the next grant goes to the oldest DIALED waiter although a proven
    /// peer outranks it by class; a grant that moved the tip resets the count (the class order holds again).
    #[test]
    fn story_20_10_the_cap_on_no_progress_grants_hands_the_next_turn_to_the_oldest_dialled_waiter() {
        let t = Instant::now();
        let ask = |g: &Arc<SyncGate>, i: u32, proven: bool| g.request_in(&node(i), if proven { Class::Proven } else { Class::Dialed }, !proven, None, t);
        // a holder that verified a header is never pre-empted, so a proven waiter cannot take its gate: only the order of the next grant is under test
        let held = |g: &Arc<SyncGate>, i: u32, proven: bool| {
            let Admit::Granted(h) = ask(g, i, proven) else { panic!("node {i} was to be granted") };
            h.lease().progress.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            h
        };
        let g = gate();
        g.shared().proven.record(node(50).as_bytes());
        let h = held(&g, 1, false);
        assert!(matches!(ask(&g, 2, false), Admit::Busy));
        assert!(matches!(ask(&g, 50, true), Admit::Busy));
        assert!(matches!(ask(&g, 3, false), Admit::Busy));
        end_grant(h, false); // one grant that moved no tip: below the cap, so the class order holds
        assert!(matches!(ask(&g, 2, false), Admit::Busy), "below the cap the proven peer is first");
        let h = held(&g, 50, true);
        end_grant(h, false); // two in a row: the cap
        assert!(matches!(ask(&g, 50, true), Admit::Busy), "at the cap the proven peer waits");
        assert!(matches!(ask(&g, 3, false), Admit::Busy), "node 2 arrived before node 3");
        assert!(matches!(ask(&g, 2, false), Admit::Granted(_)), "the oldest dialed waiter takes the fair turn");

        // a grant that moved the tip resets the count: afterwards the proven peer is ahead of an older dialed waiter again
        let g = gate();
        g.shared().proven.record(node(50).as_bytes());
        let h = held(&g, 1, false);
        end_grant(h, false);
        let h = held(&g, 2, false);
        end_grant(h, false);
        let h = held(&g, 3, false); // the fair turn (the cap was reached), and this grant moves the tip
        assert!(matches!(ask(&g, 4, false), Admit::Busy));
        end_grant(h, true);
        assert!(matches!(ask(&g, 50, true), Admit::Granted(_)), "the count was reset: the proven peer is served ahead of the older dialed waiter");
    }

    /// Strangers share ONE turn per address range: `k` inbound identities of one range are served one at a time, one per `STRANGER_RANGE_INTERVAL`; another range, and a
    /// source with no range, are not held up by them. A dialed peer is served ahead of them all, whatever `k`.
    #[test]
    fn story_20_10_strangers_share_one_rate_limited_turn_per_address_range() {
        use tari_comms::connection_manager::pool_address_group;
        let range = |s: &str| pool_address_group(&s.parse().unwrap(), &[]);
        let (a, b) = (range("/ip4/203.0.113.7/tcp/1"), range("/ip4/198.51.100.7/tcp/1"));
        assert!(a.is_some() && b.is_some() && a != b && range("/ip4/203.0.200.9/tcp/1") == a, "the same /16 is one range");
        let g = gate();
        let t0 = Instant::now();
        let k = 200u32;
        let mut served = 0u32;
        let mut at = Duration::ZERO;
        while at <= STRANGER_RANGE_INTERVAL * 3 {
            let now = t0 + at;
            for i in 0..k {
                if let Admit::Granted(t) = g.request_in(&node(i), Class::Inbound, false, a, now) {
                    served += 1;
                    drop(t);
                }
            }
            at += POLL_INTERVAL;
        }
        // one turn once seasoned (at 2 s) and one every interval after it (62 s, 122 s)
        assert_eq!(served, 3, "{k} identities of one range took {served} turns in three intervals");
        // another range, and a source with no range, are not held up by an older range that already took its turn (within the interval)
        let g = gate();
        let at = |n: u64| t0 + POLL_INTERVAL * n as u32;
        for n in 0..=1 {
            for i in 0..k {
                if let Admit::Granted(t) = g.request_in(&node(i), Class::Inbound, false, a, at(n)) {
                    assert_eq!(n, 1, "the first stranger of the range is served once seasoned");
                    drop(t);
                }
            }
        }
        for n in 2..=4 {
            for i in 0..k {
                assert!(matches!(g.request_in(&node(i), Class::Inbound, false, a, at(n)), Admit::Busy), "the range took its turn: the others wait");
            }
        }
        assert!(matches!(g.request_in(&node(9_001), Class::Inbound, false, b, at(2)), Admit::Busy), "seasoning first");
        assert!(matches!(g.request_in(&node(9_001), Class::Inbound, false, b, at(4)), Admit::Granted(_)), "another range is not held up by the first");
        assert!(matches!(g.request_in(&node(9_002), Class::Inbound, false, None, at(4)), Admit::Busy), "seasoning first");
        assert!(matches!(g.request_in(&node(9_002), Class::Inbound, false, None, at(5)), Admit::Granted(_)), "a source with no range is not rate-limited here");
        // a dialed peer is served ahead of every stranger
        let g = gate();
        for i in 0..k {
            let _ = g.request_in(&node(i), Class::Inbound, false, a, t0);
        }
        assert!(matches!(g.request_in(&node(5_000), Class::Dialed, true, None, t0), Admit::Granted(_)));
    }

    /// Four ranges whose turns last the whole `ZERO_WORK_LIMIT` fill a `STRANGER_RANGE_INTERVAL`, so the interval alone never leaves the gate to anyone else. An
    /// honest stranger of a fifth range waits for the turn in progress and one turn of each range, not for all the identities they queued before it. Ranges that arrive
    /// later do not pass it.
    #[test]
    fn a_stranger_waits_for_one_turn_of_each_other_range_and_not_for_each_identity() {
        use tari_comms::connection_manager::pool_address_group;
        let range = |n: u32| pool_address_group(&format!("/ip4/203.{n}.113.7/tcp/1").parse().unwrap(), &[]);
        let run = |ranges: u32, identities: u32, later: u32| {
            let g = gate();
            let t0 = Instant::now();
            let arrives = POLL_INTERVAL;
            let mut holder: Option<(GateTicket, Duration)> = None;
            let mut at = Duration::ZERO;
            while at <= Duration::from_secs(900) {
                if holder.as_ref().is_some_and(|(_, since)| at >= *since + ZERO_WORK_LIMIT) {
                    holder = None;
                }
                // `later` more ranges come after the honest peer
                let here = if at > arrives { ranges + later } else { ranges };
                for i in 0..identities {
                    for r in 0..here {
                        if let Admit::Granted(t) = g.request_in(&node(r * 1_000 + i), Class::Inbound, false, range(r), t0 + at) {
                            holder = Some((t, at));
                        }
                    }
                }
                if at >= arrives && matches!(g.request_in(&node(u32::MAX), Class::Inbound, false, range(200), t0 + at), Admit::Granted(_)) {
                    return at - arrives;
                }
                at += POLL_INTERVAL;
            }
            panic!("an honest stranger was not served in 900 s behind {ranges} ranges of {identities} identities");
        };
        let turn = ZERO_WORK_LIMIT + POLL_INTERVAL;
        for ranges in [1, 2, 4, 6, 12] {
            for later in [0, 6] {
                let waited = run(ranges, 6, later);
                assert!(waited <= turn * (ranges + 1) + POLL_INTERVAL * 2, "behind {ranges} ranges, {later} more after it: {waited:?}");
            }
        }
    }

    /// A peer that polls as an inbound stranger and is later dialed starts its wait as a dialed peer (it keeps no arrival or age earned as a stranger), so it cannot
    /// be due at once, nor ahead of the dialed peers that were already waiting.
    #[test]
    fn story_20_10_a_stranger_that_becomes_dialled_starts_its_wait_again() {
        let g = gate();
        let t = Instant::now();
        let Admit::Granted(holder) = g.request_in(&node(0), Class::Dialed, true, None, t) else { panic!("free gate") };
        assert!(matches!(g.request_in(&node(1), Class::Inbound, false, None, t), Admit::Busy));
        let later = t + DIALLED_PERIOD;
        assert!(matches!(g.request_in(&node(1), Class::Inbound, false, None, later - POLL_INTERVAL), Admit::Busy), "node 1 keeps asking, as a stranger");
        assert!(matches!(g.request_in(&node(2), Class::Dialed, true, None, later), Admit::Busy));
        assert!(matches!(g.request_in(&node(1), Class::Dialed, true, None, later), Admit::Busy), "node 1 turned dialed now: it is behind node 2");
        drop(holder);
        let go = later + POLL_INTERVAL;
        assert!(matches!(g.request_in(&node(1), Class::Dialed, true, None, go), Admit::Busy));
        assert!(matches!(g.request_in(&node(2), Class::Dialed, true, None, go), Admit::Granted(_)));
    }

    /// The stated bound is a constant expression of the gate's own symbols, and is the number the node prints.
    #[test]
    fn story_20_10_the_stated_bound_is_derived_from_the_gates_own_constants() {
        assert_eq!(MAX_TURN, sync_ceiling(MAX_AGC_SYNC_HEADERS));
        let per = MAX_TURN + WAITER_TTL;
        assert_eq!(DIALLED_GRANT_BOUND, DIALLED_PERIOD + per * MAX_DIALLED_WAITERS + WAITER_TTL);
        assert_eq!(dialled_grant_bound(1, ZERO_WORK_LIMIT), DIALLED_PERIOD + ZERO_WORK_LIMIT + WAITER_TTL * 2);
        assert!(dialled_grant_bound(2, ZERO_WORK_LIMIT) > dialled_grant_bound(1, ZERO_WORK_LIMIT), "the bound grows with the dialed peers, which are the node's own choice");
    }
}
