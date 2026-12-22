//! **Story 21.20 (D-835, T15): what a node says about itself, and what this wallet does with it.** Every reply of the routes this wallet reads carries two
//! additive fields (`synced`, `tip_age_secs`; field numbers in `grpc.rs`). A node that is behind, or just restarted, answers from an older chain, and without
//! these it looks exactly like the chain. This module holds the reading of them and the one rule on them: a node that says it is NOT synced, or whose tip is
//! older than [`STALE_TIP_SECS`], is not DECISIVE: nothing is archived, released, abandoned or called lost on its word ([`NodeSync::decisive`]). A node
//! that sends neither field (an older one) reads as [`SyncVerdict::Unknown`]: said as such, never as synced, and treated as before, because no older node
//! could ever be decisive otherwise.
/// What `tip_age_secs` carries when the node could not read its tip's time (the largest value).
pub const TIP_AGE_UNKNOWN: u64 = u64::MAX;

/// **How old a tip may be before the wallet calls the node stale: 600 s, ten block intervals of the 60 s target** (`mechanisms.md` §2). A synced node's tip
/// is older than that with probability about e^-10 (4.5 in 100,000) at the target; a longer silence is a chain that has stalled or a node cut off from it,
/// and either way a node's "nothing has happened to your payment" is not news. Not a consensus value: this wallet's own bound.
pub const STALE_TIP_SECS: u64 = 600;

/// What one reply said of its node's sync state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NodeSync {
    /// The node's `synced` field; `None` when the reply carried none.
    synced: Option<bool>,
    /// The node's `tip_age_secs`; meaningful only with `synced`.
    tip_age_secs: u64,
}

/// How a reply's sync fields read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncVerdict {
    /// The node said nothing about it (an older node): not known to be synced, and not known to be behind.
    Unknown,
    /// The node says it is synced and its tip is within [`STALE_TIP_SECS`].
    Current,
    /// The node says it is NOT synced (a node behind, or one that has not decided yet after a restart).
    NotSynced,
    /// The node says it is synced, and its newest block is older than [`STALE_TIP_SECS`] (or it could not say how old).
    Stale,
}

impl NodeSync {
    /// A reply with neither field.
    pub const UNKNOWN: NodeSync = NodeSync { synced: None, tip_age_secs: 0 };

    /// The fields of a reply as they came off the wire.
    pub fn from_wire(synced: Option<bool>, tip_age_secs: u64) -> NodeSync {
        NodeSync { synced, tip_age_secs }
    }

    pub fn verdict(&self) -> SyncVerdict {
        match self.synced {
            None => SyncVerdict::Unknown,
            Some(false) => SyncVerdict::NotSynced,
            Some(true) if self.tip_age_secs > STALE_TIP_SECS => SyncVerdict::Stale,
            Some(true) => SyncVerdict::Current,
        }
    }

    /// The node's tip age, when it said one it could read.
    pub fn tip_age(&self) -> Option<u64> {
        (self.synced.is_some() && self.tip_age_secs != TIP_AGE_UNKNOWN).then_some(self.tip_age_secs)
    }

    /// Whether a word of this node may decide something: false for a node that is not synced or stale. An UNKNOWN node is decisive as it always was.
    pub fn decisive(&self) -> bool {
        !matches!(self.verdict(), SyncVerdict::NotSynced | SyncVerdict::Stale)
    }
}
