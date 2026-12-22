// Copyright 2026. The AggoraCoin Project
//
// Story 21.20 (D-835, T15): **a node says when it is not the chain.** Every reply of the routes a wallet reads carries two ADDITIVE fields: `synced` (the node's
// own view that it follows the network's tip: the base node's sync flag, FALSE when the node cannot tell, so a restart before its first sync decision says
// false) and `tip_age_secs` (the age of its tip block by the tip header's timestamp against the node's clock, saturating at zero; [`TIP_AGE_UNKNOWN`] when the
// node could not read its tip's time). They are stamped in ONE place, [`SyncView::stamp`], by one server method, never by a handler of its own.
//
// ⛔ **I-10 (D-26).** The tip's time lives in the tip block's header, and the header is cut from a kept block (`header_bytes_at`), which can weigh the block
// ceiling. So it is read ONCE PER TIP: the answer is cached by the tip's hash (a hash fixes its timestamp, so the cache can never be wrong, only stale in
// the sense of being absent), and a read happens only on a cache miss, under the same bound as every status read. Worst case: one kept-block read per NEW tip
// (at most 2^25 B), however many wallet calls arrive; when the bound is full the age is [`TIP_AGE_UNKNOWN`] rather than a queue.
use std::{
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use minotari_app_grpc::tari_rpc;
use tari_core::chain_storage::chain_model_driver::ChainModelDriver;

use super::{
    agc_blocks::header_time_of,
    agc_payments::STATUS_CALLS,
};

/// What `tip_age_secs` says when the node could not read its tip's time: the largest value, so every wallet bound reads it as "too old".
pub const TIP_AGE_UNKNOWN: u64 = u64::MAX;

/// The tip's time by its hash: `(tip hash, tip timestamp)`. One entry, the latest tip read.
static TIP_TIME: Mutex<Option<([u8; 32], u64)>> = Mutex::new(None);

/// What a node says of itself on a reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SyncView {
    pub synced: bool,
    pub tip_age_secs: u64,
}

impl SyncView {
    /// The honest default: not synced, age unknown.
    pub const NOT_SYNCED: SyncView = SyncView { synced: false, tip_age_secs: TIP_AGE_UNKNOWN };

    /// Sets the two fields on `reply`. The ONE place the fields are written.
    pub fn stamp<R: SyncStamped>(self, reply: &mut R) {
        reply.set_sync(self.synced, self.tip_age_secs);
    }
}

/// A wallet-route reply that carries the two fields.
pub trait SyncStamped {
    fn set_sync(&mut self, synced: bool, tip_age_secs: u64);
}

macro_rules! stamped {
    ($($t:ty),* $(,)?) => {$(
        impl SyncStamped for $t {
            fn set_sync(&mut self, synced: bool, tip_age_secs: u64) {
                self.synced = Some(synced);
                self.tip_age_secs = tip_age_secs;
            }
        }
    )*};
}

stamped!(
    tari_rpc::SubmitAgcPaymentResponse,
    tari_rpc::AgcPaymentStatusResponse,
    tari_rpc::AgcCityCountersResponse,
    tari_rpc::AgcTermResponse,
    tari_rpc::AgcPublicNotesResponse,
    tari_rpc::AgcEncryptedOutputsResponse,
    tari_rpc::AgcCiphertextsResponse,
    tari_rpc::AgcHeaderRangeResponse,
);

/// The age of a tip whose header says `tip_time`, at `now` (both seconds since the epoch), saturating at zero.
pub fn age_of(tip_time: u64, now: u64) -> u64 {
    now.saturating_sub(tip_time)
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The node's view of itself: `node_says_synced` is the base node's own sync flag; the age is read from the model's tip. With no model (a node that does not
/// run the AGC note model) or no tip the answer is [`SyncView::NOT_SYNCED`].
pub async fn view(driver: Option<Arc<dyn ChainModelDriver>>, node_says_synced: bool) -> SyncView {
    let Some(driver) = driver else { return SyncView::NOT_SYNCED };
    let read = tokio::task::spawn_blocking(move || tip_time(driver.as_ref())).await;
    let tip_age_secs = match read {
        Ok(Some(t)) => age_of(t, now_secs()),
        _ => TIP_AGE_UNKNOWN,
    };
    SyncView { synced: node_says_synced, tip_age_secs }
}

/// The tip block's timestamp: from the one-entry cache when the tip is the one read last, else from the kept header, under the status bound.
fn tip_time(driver: &dyn ChainModelDriver) -> Option<u64> {
    let tip = driver.tip().ok().flatten()?;
    let key: [u8; 32] = tip.hash.to_vec().try_into().ok()?;
    let cached = *TIP_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((hash, t)) = cached {
        if hash == key {
            return Some(t);
        }
    }
    let _permit = STATUS_CALLS.try_acquire().ok()?;
    let (header, _) = driver.header_bytes_at(tip.height).ok().flatten()?;
    let t = header_time_of(&header)?;
    // A reorg between the two reads would leave `header` another block's: the hash at that height must still be the tip's, or nothing is said or cached.
    if driver.hash_at(tip.height).ok().flatten()?.to_vec() != key {
        return None;
    }
    *TIP_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((key, t));
    Some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn story_21_20_the_age_saturates_at_zero_and_the_default_is_not_synced() {
        assert_eq!(age_of(100, 160), 60);
        assert_eq!(age_of(200, 160), 0, "a tip stamped in the node's future is age zero, never a wrapped number");
        assert_eq!(SyncView::NOT_SYNCED, SyncView { synced: false, tip_age_secs: TIP_AGE_UNKNOWN });
        let mut r = tari_rpc::SubmitAgcPaymentResponse::default();
        SyncView { synced: true, tip_age_secs: 7 }.stamp(&mut r);
        assert_eq!((r.synced, r.tip_age_secs), (Some(true), 7));
        assert_eq!(tari_rpc::AgcHeaderRangeResponse::default().synced, None, "an unstamped reply says nothing, which a reader reads as unknown");
    }
}
