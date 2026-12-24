// Copyright 2026. The AggoraCoin Project
//
// Story 27.9 (DW-1248): **is this computer's clock wrong?** Judged from the stamps of the blocks that arrive, against
// the clock as they arrive. A stamp costs proof of work, so no single peer can move the median of the last blocks, and
// no time service is asked. The node only SAYS it: nothing here changes its time or what it accepts, and nothing reads
// the answer back into a decision.

use std::{
    collections::VecDeque,
    sync::{Mutex, MutexGuard},
};

/// An error up to this is not reported: half the 240 s future-time limit.
pub const CLOCK_LIMIT_SECS: i64 = 120;
/// How many of the last arrived blocks are judged, and the fewest that are.
pub const CLOCK_WINDOW: usize = 11;
pub const CLOCK_MIN_BLOCKS: usize = 7;
/// A node that is behind refuses blocks further ahead than the future-time limit (240 s), so from about here the error
/// is only a lower bound.
const BEHIND_SATURATES_SECS: u64 = 210;
/// How many of this node's own blocks are remembered.
const OWN_BLOCKS_KEPT: usize = 64;

/// What the clock looks like against the blocks: which way, and about how many seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockError {
    Behind(u64),
    Ahead(u64),
}

impl ClockError {
    /// The one line of the alert.
    pub fn detail(self) -> String {
        let size = match self {
            ClockError::Behind(s) if s >= BEHIND_SATURATES_SECS => format!("at least {s} s behind"),
            ClockError::Behind(s) => format!("about {s} s behind"),
            ClockError::Ahead(s) => format!("about {s} s ahead of"),
        };
        let tail = if matches!(self, ClockError::Behind(_)) {
            " the times in"
        } else {
            ""
        };
        format!(
            "this computer's clock looks {size}{tail} the blocks that arrive; turn on time synchronisation \
             (see \"Keep the clock right\" in the getting-started guide)"
        )
    }

    /// The word on the status line.
    pub fn status_word(self) -> String {
        match self {
            ClockError::Behind(s) => format!("WRONG, behind ~{s}s"),
            ClockError::Ahead(s) => format!("WRONG, ahead ~{s}s"),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Sample {
    arrived: u64,
    stamp: i64,
    /// Stamp minus this clock as the block arrived: above zero only if this clock is behind (or the miner's is ahead).
    ahead: i64,
    /// This clock as the block BEFORE arrived minus this block's stamp: a miner stamps after it has the parent, so
    /// above zero only if this clock is ahead. It does not grow with a slow block or an old template.
    behind: i64,
}

/// The blocks watched. Pure of the clock: every method is given the instants.
#[derive(Debug, Default)]
pub struct ClockWatch {
    previous_wall: Option<i64>,
    samples: VecDeque<Sample>,
    verdict: Option<ClockError>,
}

fn median(mut values: Vec<i64>) -> i64 {
    values.sort_unstable();
    values.get(values.len() / 2).copied().unwrap_or(0)
}

/// To the nearest 10 s.
fn rough(secs: i64) -> u64 {
    secs.unsigned_abs().saturating_add(5) / 10 * 10
}

impl ClockWatch {
    /// A new tip block: `arrived` on a monotonic clock, `wall` this computer's clock, `stamp` the block's time. `own`
    /// blocks carry this computer's (or its miner's) time, so they say nothing about it.
    pub fn observe(&mut self, arrived: u64, wall: u64, stamp: u64, own: bool) {
        let as_signed = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
        let (wall, stamp) = (as_signed(wall), as_signed(stamp));
        let previous = self.previous_wall.replace(wall);
        // The first tip read may be of any age
        let Some(previous) = previous.filter(|_| !own) else {
            return;
        };
        if self.samples.len() >= CLOCK_WINDOW {
            self.samples.pop_front();
        }
        self.samples.push_back(Sample {
            arrived,
            stamp,
            ahead: stamp.saturating_sub(wall),
            behind: previous.saturating_sub(stamp),
        });
        self.judge();
    }

    fn judge(&mut self) {
        if self.samples.len() < CLOCK_MIN_BLOCKS {
            return;
        }
        let ahead = median(self.samples.iter().map(|s| s.ahead).collect());
        if ahead > CLOCK_LIMIT_SECS {
            self.verdict = Some(ClockError::Behind(rough(ahead)));
            return;
        }
        let behind = median(self.samples.iter().map(|s| s.behind).collect());
        if behind <= CLOCK_LIMIT_SECS {
            self.verdict = None;
            return;
        }
        // A node catching up also reads old stamps, but takes them far faster than they were made: then nothing is
        // concluded
        let taken = self
            .samples
            .back()
            .map_or(0, |s| s.arrived)
            .saturating_sub(self.samples.front().map_or(0, |s| s.arrived));
        let newest = self.samples.iter().map(|s| s.stamp).max().unwrap_or(0);
        let oldest = self.samples.iter().map(|s| s.stamp).min().unwrap_or(0);
        let made = newest.saturating_sub(oldest).unsigned_abs();
        if taken.saturating_mul(4) >= made.saturating_mul(3) {
            self.verdict = Some(ClockError::Ahead(rough(behind)));
        }
    }

    /// The last conclusion; it stands until the blocks say otherwise.
    pub fn verdict(&self) -> Option<ClockError> {
        self.verdict
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

static OWN_BLOCKS: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static STATUS: Mutex<Option<ClockError>> = Mutex::new(None);

/// A block this node was handed by its miner (hex hash).
pub fn note_own_block(hash: String) {
    let mut own = lock(&OWN_BLOCKS);
    if own.len() >= OWN_BLOCKS_KEPT {
        own.pop_front();
    }
    own.push_back(hash);
}

pub fn is_own_block(hash: &str) -> bool {
    lock(&OWN_BLOCKS).iter().any(|h| h == hash)
}

/// For the status line only.
pub fn publish(verdict: Option<ClockError>) {
    *lock(&STATUS) = verdict;
}

pub fn published() -> Option<ClockError> {
    *lock(&STATUS)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The network's true time at the first block.
    const START: i64 = 1_800_000_000;

    /// `n` blocks a minute apart reach a node whose clock is `error` seconds off. A block is stamped `solved` seconds
    /// after its parent (0: a template made at once; 60: the miner re-stamps to the end) and reaches the node 1 s
    /// after it is solved, or once the node's clock accepts its stamp.
    struct Net {
        true_now: i64,
        watch: ClockWatch,
    }

    impl Net {
        fn new() -> Net {
            Net {
                true_now: START,
                watch: ClockWatch::default(),
            }
        }

        fn run(&mut self, n: usize, error: i64, solved: i64, miner_error: i64) {
            for _ in 0..n {
                let stamp = self.true_now + solved + miner_error;
                let due = self.true_now + 61;
                self.true_now = due.max(stamp - 240 - error);
                let wall = self.true_now + error;
                self.watch
                    .observe((self.true_now - START) as u64, wall as u64, stamp as u64, false);
            }
        }
    }

    #[test]
    fn story_27_9_a_clock_300_s_off_either_way_is_named() {
        for solved in [0, 60] {
            let mut ahead = Net::new();
            ahead.run(12, 300, solved, 0);
            let Some(ClockError::Ahead(secs)) = ahead.watch.verdict() else {
                panic!("{solved}: {:?}", ahead.watch.verdict());
            };
            assert!((230..=310).contains(&secs), "{secs}");

            let mut behind = Net::new();
            behind.run(20, -300, solved, 0);
            let Some(ClockError::Behind(secs)) = behind.watch.verdict() else {
                panic!("{solved}: {:?}", behind.watch.verdict());
            };
            assert!((230..=300).contains(&secs), "{secs}");
        }
    }

    #[test]
    fn story_27_9_a_few_seconds_off_and_slow_blocks_are_silent() {
        for error in [-20, 0, 20] {
            let mut net = Net::new();
            net.run(30, error, 0, 0);
            assert_eq!(net.watch.verdict(), None, "{error}");
        }
        // Ten minutes a block, each stamped when its template was made: old stamps, a right clock
        let mut watch = ClockWatch::default();
        for i in 0..20u64 {
            watch.observe(
                i * 600,
                1_800_000_000 + i * 600,
                1_800_000_000 + i.saturating_sub(1) * 600 + 2,
                false,
            );
        }
        assert_eq!(watch.verdict(), None);
    }

    #[test]
    fn story_27_9_a_few_blocks_with_false_times_are_silent() {
        for lie in [240, -600] {
            let mut net = Net::new();
            for _ in 0..6 {
                net.run(3, 0, 0, 0);
                net.run(2, 0, 0, lie);
                assert_eq!(net.watch.verdict(), None, "{lie}");
            }
        }
    }

    #[test]
    fn story_27_9_catching_up_is_not_a_fast_clock() {
        // A day of old blocks, taken ten a second
        let mut watch = ClockWatch::default();
        for i in 0..200u64 {
            watch.observe(i / 10, 1_800_086_400 + i / 10, 1_800_000_000 + i * 60, false);
            assert_eq!(watch.verdict(), None, "{i}");
        }
    }

    #[test]
    fn story_27_9_it_clears_when_the_clock_is_right_again() {
        for error in [-300, 300] {
            let mut net = Net::new();
            net.run(20, error, 0, 0);
            assert!(net.watch.verdict().is_some(), "{error}");
            net.run(CLOCK_WINDOW, 0, 0, 0);
            assert_eq!(net.watch.verdict(), None, "{error}");
        }
    }

    #[test]
    fn story_27_9_this_nodes_own_blocks_say_nothing() {
        let mut net = Net::new();
        for _ in 0..12 {
            net.run(1, 300, 0, 0);
            // Its own block, stamped by the same wrong clock
            let wall = (net.true_now + 300) as u64;
            net.watch.observe((net.true_now - START) as u64, wall, wall, true);
        }
        assert!(
            matches!(net.watch.verdict(), Some(ClockError::Ahead(_))),
            "{:?}",
            net.watch.verdict()
        );
    }
}
