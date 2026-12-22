// Copyright 2026. The AggoraCoin Project
//
// Story 2.6c: **the view-tag endpoint** of Story 3.2's scan. A wallet finds its payments by testing a 1-byte view tag
// per output (D-17). ⚠️ Corrected by Story 22.6 (2026-11-28): the "~96 MB a day instead of ~7.6 GB" once claimed here
// (`design.md` §9, as then derived) is history. Since Story 16.9 the wallet's gRPC source fetches every ciphertext of
// every scanned block that has one, whatever the tags say, so the tag saves it no download.
// The logic is `NoteTree::view_tags`; this is the bounded, remote-facing wrapper around it.
//
// **I-10: one request cannot cost O(chain).** The range has a named maximum, `MAX_VIEW_TAG_RANGE`, and a request over it is
// refused with its own reason (`ViewTagError::RangeTooLarge`) *before* the range is clamped to the tree's size, so an
// attacker learns nothing about the tree from how the refusal fires, and `(0, u64::MAX)` costs one subtraction.
//
// **What it serves:** byte 0 of each output's tag field, in leaf order, and nothing else (the outputs are not transferred).
// ⛔ It does **not** serve `epk` uncompressed (D-33 item 8's option): that needs a per-output ciphertext store that does not
// exist (DW-69), and the compressed `epk` is on chain. DW-69's `epk` option stays open.
use crate::chain_storage::notes::{NoteTree, NoteTreeError, MAX_VIEW_TAG_RANGE};

/// Why a view-tag request was refused.
#[derive(Debug, thiserror::Error)]
pub enum ViewTagError {
    /// The range is wider than `MAX_VIEW_TAG_RANGE` (its own reason, distinct from every storage failure).
    #[error("the range is {requested} outputs, over the {max} a single request may span (I-10): ask again in pieces")]
    RangeTooLarge { requested: u64, max: u64 },
    /// The tree could not answer (a storage fault or a desync): never a partial answer.
    #[error("note tree: {0}")]
    Tree(NoteTreeError),
    /// The node has no AGC chain state to serve from (the note model is off).
    #[error("this node serves no view tags: the AGC note model is off")]
    NotServed,
}

/// What a request for `[start, end)` returned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewTags {
    /// The first output index served.
    pub start: u64,
    /// Byte 0 of each output's tag field from `start`, up to `end` or the tree's size, whichever is lower.
    pub tags: Vec<u8>,
    /// How many outputs the tree holds, so a scanner knows where the chain ends.
    pub next_index: u64,
}

/// Where a remote-facing endpoint gets view tags from. The gRPC server holds one of these and never the chain state itself
/// (the state is not `Send`; Story 2.6d decides what owns it), so the endpoint is testable with a stub and unreachable when
/// there is none.
pub trait ViewTagSource: Send + Sync {
    fn view_tags(&self, start: u64, end: u64) -> Result<ViewTags, ViewTagError>;
}

/// Serves `[start, end)` from `notes`: the range cap first, then the tree.
pub fn view_tags_of(notes: &NoteTree, start: u64, end: u64) -> Result<ViewTags, ViewTagError> {
    let requested = end.saturating_sub(start);
    if requested > MAX_VIEW_TAG_RANGE {
        return Err(ViewTagError::RangeTooLarge { requested, max: MAX_VIEW_TAG_RANGE });
    }
    let tags = notes.view_tags(start, end).map_err(|e| match e {
        NoteTreeError::ViewTagRangeTooLarge { requested, max } => ViewTagError::RangeTooLarge { requested, max },
        other => ViewTagError::Tree(other),
    })?;
    Ok(ViewTags { start, tags, next_index: notes.next_index() })
}
