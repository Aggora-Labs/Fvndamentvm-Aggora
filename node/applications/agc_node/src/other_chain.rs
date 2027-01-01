// Copyright 2027. The AggoraCoin Project
//
// Asks the peers this node chose whether they are on the chain it follows. A node that is behind takes the blocks of whoever serves it, and after
// `MAX_AGC_SYNC_HEADERS` blocks past a split it cannot go back. Another peer may know of a chain with more work all that time, and the node would not say so.
//
// It is a question for the operator's alert (`alerts.rs`) and nothing else. It runs in the poll of the peer that is asked, after that poll was given no turn, so the peer
// that serves and the sync gate know nothing of it. It sets nobody aside, and an answer is a claim: it proves nothing and decides nothing. `[CANDIDATE]`.
use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
    time::Duration,
};

use tari_common_types::types::FixedHash;
use tari_comms::peer_manager::NodeId;
use tari_core::{
    base_node::sync::agc_sync::{AgcSyncPeer, AgcTipClaim},
    chain_storage::chain_model_driver::{ChainModelDriver, DrivenTip},
};
use tokio::time;

/// The peers are asked again once the tip has moved this many blocks: ten times before the way back is lost.
pub(crate) const ASK_EVERY_BLOCKS: u64 = 144;

/// Two chains that part less than this below the tip are an ordinary reorganisation, and nobody is asked about it.
pub(crate) const ORDINARY_DEPTH: u64 = 64;

/// The shortest time between two rounds of questions, however fast the blocks come.
pub(crate) const ASK_PAUSE: Duration = Duration::from_secs(10);

/// A round in which a peer named another chain, or did not answer, is repeated after this long. It is less than half of `ALERT_OTHER_CHAIN_SECS`,
/// so one lost answer does not clear the alert.
pub(crate) const ASK_AGAIN: Duration = Duration::from_secs(240);

/// The time one peer has for all its answers (three at most). Only its own next poll waits for them.
pub(crate) const ANSWER_LIMIT: Duration = Duration::from_secs(5);

/// How many peers one round asks besides those the operator named: as many as the node's outbound pool holds.
const MAX_DIALLED: usize = 12;

/// What the serving peer claimed still counts this long after its turn: between two turns of a long sync a lighter chain is not news.
const CLAIM_KEPT: Duration = Duration::from_secs(60);

/// The heights of this node's chain that one question looks back over, `SEARCH_STEP` apart. 64 points are the most a request may hold, and together they
/// reach past the last block this node can go back to.
const SEARCH_POINTS: u64 = 64;
const SEARCH_STEP: u64 = 23;

/// Where a peer says its chain leaves this node's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Parting {
    /// The last block both chains have, or, if not `exact`, a block the other chain already lacks.
    pub height: u64,
    pub exact: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Answer {
    /// `None`: the peer was not asked, did not answer, or is on this node's chain.
    pub parts: Option<Parting>,
    /// A question was left unanswered, so the session may still carry a late answer.
    pub silent: bool,
}

struct Serving {
    peer: NodeId,
    work: u128,
    ended: Option<time::Instant>,
}

struct Round {
    height: u64,
    at: time::Instant,
    asked: HashSet<NodeId>,
    dialled: usize,
    /// Somebody named another chain or said nothing.
    open: bool,
}

#[derive(Default)]
struct State {
    serving: Option<Serving>,
    round: Option<Round>,
}

/// Whom this node syncs from, and when it last asked the others.
#[derive(Default)]
pub(crate) struct ChainWatch {
    state: Mutex<State>,
}

/// A peer's turn to serve, until it is dropped.
pub(crate) struct Turn<'a>(&'a ChainWatch);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        if let Some(serving) = &mut self.0.state().serving {
            serving.ended = Some(time::Instant::now());
        }
    }
}

impl ChainWatch {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn turn(&self, peer: &NodeId, theirs: &Option<AgcTipClaim>) -> Turn<'_> {
        let work = theirs.as_ref().and_then(|t| t.work).unwrap_or(0);
        self.state().serving = Some(Serving { peer: peer.clone(), work, ended: None });
        Turn(self)
    }

    /// Is `peer`, which claims `claimed` work, to be asked now? A yes counts as asked.
    fn due(&self, peer: &NodeId, named: bool, claimed: u128, height: u64, own: u128, now: time::Instant) -> bool {
        let mut state = self.state();
        let serving = state.serving.as_ref().filter(|s| s.ended.is_none_or(|ended| now.saturating_duration_since(ended) < CLAIM_KEPT));
        if height <= ORDINARY_DEPTH || claimed <= serving.map_or(own, |s| own.max(s.work)) || serving.is_some_and(|s| s.ended.is_none() && s.peer == *peer) {
            return false;
        }
        let over = state.round.as_ref().is_none_or(|r| {
            let since = now.saturating_duration_since(r.at);
            since >= ASK_PAUSE && (height.abs_diff(r.height) >= ASK_EVERY_BLOCKS || (r.open && since >= ASK_AGAIN))
        });
        if over {
            state.round = None;
        }
        let round = state.round.get_or_insert_with(|| Round { height, at: now, asked: HashSet::new(), dialled: 0, open: false });
        if (!named && round.dialled >= MAX_DIALLED) || !round.asked.insert(peer.clone()) {
            return false;
        }
        round.dialled += usize::from(!named);
        true
    }

    /// Asks `peer`, if it is its time, whether it holds the chain this node is on, and if not, where the two part. Only a peer this node `dialled` or the operator
    /// `named` is asked: anybody can connect to this node and say anything.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn ask(
        &self,
        peer: &NodeId,
        dialled: bool,
        named: bool,
        rpc: &dyn AgcSyncPeer,
        theirs: &Option<AgcTipClaim>,
        ours: &Option<(DrivenTip, Option<u128>)>,
        driver: &Arc<dyn ChainModelDriver>,
    ) -> Answer {
        let (Some(claimed), Some((tip, own))) = (theirs.as_ref().and_then(|t| t.work), ours) else {
            return Answer::default();
        };
        let now = time::Instant::now();
        if !(dialled || named) || !self.due(peer, named, claimed, tip.height, own.unwrap_or(0), now) {
            return Answer::default();
        }
        let mut parts = None;
        let silent = time::timeout_at(now + ANSWER_LIMIT, find_parting(rpc, driver, tip.height, &mut parts)).await.ok().flatten().is_none();
        if silent || parts.is_some() {
            if let Some(round) = &mut self.state().round {
                round.open = true;
            }
        }
        Answer { parts, silent }
    }
}

/// Three questions at most. What is known so far is in `parts`, so a peer that stops answering on the way has still said what it said. `None`: no answer.
async fn find_parting(rpc: &dyn AgcSyncPeer, driver: &Arc<dyn ChainModelDriver>, tip: u64, parts: &mut Option<Parting>) -> Option<()> {
    let mut above = tip - ORDINARY_DEPTH;
    if held_by(rpc, driver, vec![tip, above]).await?.is_some() {
        return Some(());
    }
    *parts = Some(Parting { height: above, exact: false });
    let mut heights: Vec<u64> = (1..=SEARCH_POINTS).map(|i| above.saturating_sub(i * SEARCH_STEP)).collect();
    heights.dedup();
    let lowest = heights.last().copied()?;
    let Some(held) = held_by(rpc, driver, heights.clone()).await? else {
        *parts = Some(Parting { height: lowest, exact: false });
        return Some(());
    };
    *parts = Some(Parting { height: held, exact: true });
    above = heights.into_iter().rev().find(|h| *h > held).unwrap_or(above);
    if above - held > 1 {
        if let Some(height) = held_by(rpc, driver, (held + 1..above).rev().collect()).await? {
            *parts = Some(Parting { height, exact: true });
        }
    }
    Some(())
}

/// The first of `heights` (falling) at which the peer holds this node's block. `None`: no answer, or one that names a height it was not asked about.
async fn held_by(rpc: &dyn AgcSyncPeer, driver: &Arc<dyn ChainModelDriver>, heights: Vec<u64>) -> Option<Option<u64>> {
    let (driver, asked) = (driver.clone(), heights.clone());
    let read = move || asked.into_iter().map(|h| Some((h, driver.hash_at(h).ok()??))).collect::<Option<Vec<(u64, FixedHash)>>>();
    let points = tokio::task::spawn_blocking(read).await.ok()??;
    let held = rpc.find_split(points).await.ok()?;
    held.is_none_or(|h| heights.contains(&h)).then_some(held)
}
