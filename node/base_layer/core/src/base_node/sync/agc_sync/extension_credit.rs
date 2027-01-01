// Copyright 2027. The AggoraCoin Project
//
// How many blocks this node takes from its peers before it must ask the others which chain they are on.
//
// A block that extends the tip is applied at once, and a node cannot go back further than one branch (`MAX_AGC_SYNC_HEADERS` blocks, the
// rewind cap). So a node that is behind and takes more than that from ONE peer may find the network's chain out of reach. The blocks are
// counted here as they are TAKEN, by a sync or by a push. What a peer says about the gap is not used: one that always claims three blocks
// more is counted like one that claims three thousand.
//
// It is this node's own policy. It decides when to ask, never whether a block is valid.
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

use super::MAX_AGC_SYNC_HEADERS;

/// The blocks a node may take after it has looked around. A tenth of the rewind cap, for two reasons. Several looks come while the node can still
/// go back. And it goes back by the ordinary fork choice, which weighs the blocks the node holds past the split against one branch of the other
/// chain: difficulty rises by at most 1 % a block, so this few blocks cannot outweigh so many, unless the other chain's difficulty fell by more
/// than half.
pub const EXTENSION_CREDIT: u64 = MAX_AGC_SYNC_HEADERS / 10;

/// The blocks a node takes while nobody else answers, before it waits for somebody to. Still short of the rewind cap.
pub const UNHEARD_LIMIT: u64 = MAX_AGC_SYNC_HEADERS * 3 / 4;

/// How long it waits, once, until somebody does answer. A node with one single peer pays it once after a start. So somebody who is the only peer
/// to answer for this long still leads the node where they like.
pub const UNHEARD_WAIT: Duration = Duration::from_secs(120);

/// What a start gives. Enough for a node that was restarted to catch up as it always did, and little, so that restarts do not add up to a
/// branch.
pub const EXTENSION_CREDIT_AT_START: u64 = 64;

/// One block of credit comes back in this time: twice the pace of the chain, so a node at the tip does not run out when a few blocks come
/// quickly. A branch that grows that slowly is seen by the poll, which asks every peer for its tip all the time.
pub const EXTENSION_CREDIT_PERIOD: Duration = Duration::from_secs(30);

const _: () = assert!(EXTENSION_CREDIT_AT_START < EXTENSION_CREDIT && UNHEARD_LIMIT + EXTENSION_CREDIT < MAX_AGC_SYNC_HEADERS);

/// The credit: one per node, held by its chain model's driver, because syncs and pushes both spend it.
pub struct ExtensionCredit {
    /// Set by a sync loop that can ask other peers. Until then nobody could give the credit back, so it holds nothing up.
    armed: AtomicBool,
    state: Mutex<State>,
}

struct State {
    left: u64,
    since: Instant,
    /// The blocks taken since somebody last answered a look.
    unheard: u64,
    /// What is left of [`UNHEARD_WAIT`].
    wait: Duration,
}

impl Default for ExtensionCredit {
    fn default() -> Self {
        Self { armed: AtomicBool::new(false), state: Mutex::new(State { left: EXTENSION_CREDIT_AT_START, since: Instant::now(), unheard: 0, wait: UNHEARD_WAIT }) }
    }
}

impl ExtensionCredit {
    pub fn arm(&self) {
        self.armed.store(true, Ordering::SeqCst);
    }

    /// The blocks that may still be taken.
    pub fn left(&self) -> u64 {
        self.left_at(Instant::now())
    }

    fn left_at(&self, now: Instant) -> u64 {
        let mut s = self.lock();
        let periods = now.saturating_duration_since(s.since).as_secs() / EXTENSION_CREDIT_PERIOD.as_secs();
        if periods > 0 {
            s.left = s.left.saturating_add(periods).min(EXTENSION_CREDIT);
            // The part of a period that has run is kept.
            s.since += Duration::from_secs(periods.saturating_mul(EXTENSION_CREDIT_PERIOD.as_secs()));
        }
        s.left
    }

    /// Must the node look around before it takes one more block?
    pub fn is_spent(&self) -> bool {
        self.armed.load(Ordering::SeqCst) && self.left() == 0
    }

    pub fn spend(&self, blocks: u64) {
        self.left();
        let mut s = self.lock();
        s.left = s.left.saturating_sub(blocks);
        s.unheard = s.unheard.saturating_add(blocks);
    }

    /// The node has looked around, and may go on.
    pub fn restore(&self) {
        let mut s = self.lock();
        (s.left, s.since) = (EXTENSION_CREDIT, Instant::now());
    }

    /// Somebody answered.
    pub fn heard(&self) {
        let mut s = self.lock();
        (s.unheard, s.wait) = (0, UNHEARD_WAIT);
    }

    pub fn unheard(&self) -> u64 {
        self.lock().unheard
    }

    /// Nobody answered: must the node wait before it takes `taking` blocks more?
    pub fn must_wait(&self, taking: u64) -> bool {
        let s = self.lock();
        s.unheard.saturating_add(taking) > UNHEARD_LIMIT && !s.wait.is_zero()
    }

    /// The node waited this long. Returns whether that was the last of it.
    pub fn waited(&self, time: Duration) -> bool {
        let mut s = self.lock();
        s.wait = s.wait.saturating_sub(time);
        s.wait.is_zero()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_credit_is_spent_by_blocks_and_comes_back_at_the_pace_of_the_chain() {
        let credit = ExtensionCredit::default();
        let start = Instant::now();
        assert_eq!(credit.left(), EXTENSION_CREDIT_AT_START);
        credit.spend(EXTENSION_CREDIT_AT_START + 5);
        assert!(!credit.is_spent(), "nobody could give it back yet");
        credit.arm();
        assert!(credit.is_spent());
        assert_eq!(credit.left_at(start + EXTENSION_CREDIT_PERIOD * 3 + Duration::from_secs(1)), 3);
        assert_eq!(credit.left_at(start + EXTENSION_CREDIT_PERIOD * 100_000), EXTENSION_CREDIT, "never more than a full one");
        credit.spend(EXTENSION_CREDIT);
        credit.restore();
        assert_eq!(credit.left(), EXTENSION_CREDIT);
    }

    #[test]
    fn a_node_nobody_answers_waits_once_while_it_can_still_go_back() {
        let credit = ExtensionCredit::default();
        credit.spend(UNHEARD_LIMIT - EXTENSION_CREDIT);
        assert!(!credit.must_wait(EXTENSION_CREDIT));
        credit.spend(1);
        assert!(credit.must_wait(EXTENSION_CREDIT));
        assert!(!credit.waited(UNHEARD_WAIT - Duration::from_secs(1)) && credit.must_wait(EXTENSION_CREDIT));
        assert!(credit.waited(Duration::from_secs(5)) && !credit.must_wait(EXTENSION_CREDIT), "it goes on alone");
        credit.heard();
        assert!(!credit.must_wait(EXTENSION_CREDIT));
        credit.spend(UNHEARD_LIMIT);
        assert!(credit.must_wait(EXTENSION_CREDIT), "and waits again after an answer");
    }
}
