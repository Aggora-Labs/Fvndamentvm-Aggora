// Copyright 2026. The AggoraCoin Project
//
// Story 16.26 (D-817): **the two read routes `agc_digest` reads a node through** (`GetAgcBlockRange`, `GetAgcChainHealth`), kept out of the server's
// trait impl so they are tested without building a node (as `agc_public_notes` is). ADDITIVE and READ-ONLY: they change no state, they are OFF unless an
// operator names them in `grpc_server_allow_methods`, and they sit in the reachable-surface table (`surface.rs`).
//
// What they serve. The block route serves the canonical bytes of whole blocks the node already keeps for peer sync, each with the hash of the chain
// index: the digest derives every figure of a day (weight, fees, medians, `(owed, age)`) from those bytes, never from the node's say-so. The health
// route serves the tip, the pruning floor and three COUNTERS (refused proofs, unverified drops, and the archive census of Story 16.27); a figure the
// node does not count is ABSENT, never zero.
//
// ⛔ **I-10 (D-26): one request cannot cost O(chain), and a hostile reader cannot make the node ship more than a named bound.** The block route's range
// has a named maximum (`MAX_DIGEST_RANGE`) checked FIRST, by arithmetic alone and BEFORE anything is read, refused with `out_of_range` and never
// truncated; its response has a byte bound (`MAX_DIGEST_RESPONSE_BYTES`) far under the transport's message limit, served as far as whole blocks reach
// with `next_height` saying where to continue; a single block over the byte bound is named in `too_large` and not served. Reads draw on the same
// concurrent-read bound as status reads. Genesis is never served (every node derives its own). A range at or below this node's pruning floor is
// refused as `not_found` "pruned below F", never answered with an empty success.
use std::sync::Arc;

use minotari_app_grpc::tari_rpc;
use tari_core::chain_storage::chain_model_driver::{ChainModelDriver, DriverError};
use tonic::Status;

use super::agc_payments::{busy_reading, status_of, unimplemented, MAX_CONCURRENT_STATUS_CALLS, STATUS_CALLS};

/// The widest range of blocks one `GetAgcBlockRange` request may span (I-10). At the median floor a block is at most 54,460 B, so this many blocks
/// fit [`MAX_DIGEST_RESPONSE_BYTES`] with room; a wider median is served in more, shorter pages.
pub const MAX_DIGEST_RANGE: u64 = 64;

/// The most block bytes one `GetAgcBlockRange` response carries (4 MiB, half the 8 MiB transport message limit of `MAX_GRPC_MESSAGE_SIZE`).
pub const MAX_DIGEST_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

const _: () = assert!(MAX_DIGEST_RESPONSE_BYTES < 8 * 1024 * 1024);

fn too_wide(requested: u64) -> Status {
    Status::out_of_range(format!(
        "the range is {requested} blocks, over the {MAX_DIGEST_RANGE} a single block-range read may span: ask again in pieces"
    ))
}

/// `GetAgcBlockRange`.
pub async fn respond_range(
    driver: Option<Arc<dyn ChainModelDriver>>,
    request: tari_rpc::AgcRangeRequest,
) -> Result<tari_rpc::AgcRangeResponse, Status> {
    respond_range_bounded(&STATUS_CALLS, MAX_CONCURRENT_STATUS_CALLS, driver, request).await
}

async fn respond_range_bounded(
    calls: &'static tokio::sync::Semaphore,
    bound: usize,
    driver: Option<Arc<dyn ChainModelDriver>>,
    request: tari_rpc::AgcRangeRequest,
) -> Result<tari_rpc::AgcRangeResponse, Status> {
    let driver = driver.ok_or_else(unimplemented)?;
    let (start, end) = (request.start_height, request.end_height);
    if end < start {
        return Err(Status::invalid_argument(format!("the range is inverted: end {end} is below start {start}")));
    }
    // The cap, first, by arithmetic alone: a refusal never depends on the chain or on a permit, and reads nothing.
    let requested = end - start;
    if requested > MAX_DIGEST_RANGE {
        return Err(too_wide(requested));
    }
    let permit = calls.try_acquire().map_err(|_| busy_reading(bound))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        read_range(driver.as_ref(), start, end)
    })
    .await
    .map_err(|e| Status::internal(format!("the block-range task failed: {e}")))?
}

fn read_range(driver: &dyn ChainModelDriver, start: u64, end: u64) -> Result<tari_rpc::AgcRangeResponse, Status> {
    let tip = driver
        .tip()
        .map_err(status_of)?
        .ok_or_else(|| Status::unavailable("the chain has no genesis yet"))?;
    let floor = driver.pruning_floor().map_err(status_of)?.unwrap_or(0);
    // Genesis is never served: the first height read is 1.
    let first = start.max(1);
    let stop = end.min(tip.height.saturating_add(1));
    if first < stop && first < floor {
        return Err(Status::not_found(format!(
            "pruned below {floor}: this node holds no whole block at height {first}; ask from {floor} (the pruning floor) or read another node"
        )));
    }
    let mut blocks = Vec::new();
    let mut too_large = Vec::new();
    let mut total = 0usize;
    let mut next_height = stop.max(first);
    for h in first..stop {
        let bytes = driver
            .block_bytes_at(h)
            .map_err(status_of)?
            .ok_or_else(|| Status::failed_precondition(format!("this node does not hold the block at height {h}")))?;
        if bytes.len() > MAX_DIGEST_RESPONSE_BYTES {
            too_large.push(h);
            continue;
        }
        if !blocks.is_empty() && total + bytes.len() > MAX_DIGEST_RESPONSE_BYTES {
            next_height = h;
            break;
        }
        let hash = driver
            .hash_at(h)
            .map_err(status_of)?
            .ok_or_else(|| Status::failed_precondition(format!("this node's chain index has no hash at height {h}")))?;
        total += bytes.len();
        blocks.push(tari_rpc::AgcRangeBlock { height: h, hash: hash.to_vec(), block: bytes });
    }
    Ok(tari_rpc::AgcRangeResponse {
        tip_height: tip.height,
        tip_hash: tip.hash.to_vec(),
        pruning_floor: floor,
        max_range: MAX_DIGEST_RANGE,
        max_response_bytes: MAX_DIGEST_RESPONSE_BYTES as u64,
        blocks,
        next_height,
        too_large,
    })
}

/// `GetAgcChainHealth`.
pub async fn respond_health(driver: Option<Arc<dyn ChainModelDriver>>) -> Result<tari_rpc::AgcChainHealthResponse, Status> {
    respond_health_bounded(&STATUS_CALLS, MAX_CONCURRENT_STATUS_CALLS, driver, census).await
}

/// The archive census (`(full, seen)`), the one figure that is not the driver's.
fn census() -> (u32, u32) {
    let c = crate::archive_census::ArchiveCensus::global().counts();
    let seen = c.full + c.pruned + c.unknown;
    (u32::try_from(c.full).unwrap_or(u32::MAX), u32::try_from(seen).unwrap_or(u32::MAX))
}

/// ⭐ **Story 16.30 (D-823): every drop reason and its count, for the health route.** The node's own (`drop_counters`) plus the junk-proof defence's three when this
/// driver has a pool; a reason the node cannot count is ABSENT, never zero. A reader of a response from an older node sees an EMPTY map: see [`counted`].
fn drop_counts_of(junk: Option<&tari_core::chain_storage::chain_model_driver::DrivenJunkCounters>) -> std::collections::HashMap<String, u64> {
    let mut m: std::collections::HashMap<String, u64> = crate::drop_counters::snapshot().into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    if let Some(j) = junk {
        use tari_core::agc_service::junk_defence::JunkDrop;
        m.insert(JunkDrop::PeerOverQuota.name().to_string(), j.dropped_peer_over_quota);
        m.insert(JunkDrop::NodeBudget.name().to_string(), j.dropped_node_budget);
        m.insert(JunkDrop::ContendedShare.name().to_string(), j.dropped_contended_share);
    }
    m
}

/// How a reader takes a response's drop counts: `None` ("not counted") for a node built before Story 16.30, which sends an empty map; never zero.
pub fn counted(r: &tari_rpc::AgcChainHealthResponse) -> Option<&std::collections::HashMap<String, u64>> {
    (!r.drop_counts.is_empty()).then_some(&r.drop_counts)
}

async fn respond_health_bounded(
    calls: &'static tokio::sync::Semaphore,
    bound: usize,
    driver: Option<Arc<dyn ChainModelDriver>>,
    census: fn() -> (u32, u32),
) -> Result<tari_rpc::AgcChainHealthResponse, Status> {
    let driver = driver.ok_or_else(unimplemented)?;
    let permit = calls.try_acquire().map_err(|_| busy_reading(bound))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let tip = driver
            .tip()
            .map_err(status_of)?
            .ok_or_else(|| Status::unavailable("the chain has no genesis yet"))?;
        let floor = driver.pruning_floor().map_err(status_of)?;
        // A counter this driver cannot give is ABSENT; any other failure of the read is the node's fault and says so.
        let counters = match driver.junk_counters() {
            Ok(c) => Some(c),
            Err(DriverError::Unavailable(_)) | Err(DriverError::NoChainModel) => None,
            Err(e) => return Err(status_of(e)),
        };
        let (full, seen) = census();
        let drop_counts = drop_counts_of(counters.as_ref());
        Ok(tari_rpc::AgcChainHealthResponse {
            tip_height: tip.height,
            tip_hash: tip.hash.to_vec(),
            prunes: floor.is_some(),
            pruning_floor: floor.unwrap_or(0),
            junk_proof_refusals: counters.map(|c| c.failed_proofs),
            payments_dropped_without_verification: counters.map(|c| c.payments_dropped_without_verification),
            counted_since: counters.map(|c| c.counted_since),
            full_archive_peers: Some(full),
            peers_seen: Some(seen),
            drop_counts,
        })
    })
    .await
    .map_err(|e| Status::internal(format!("the chain-health task failed: {e}")))?
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tari_common_types::types::FixedHash;
    use tari_core::chain_storage::chain_model_driver::{
        DrivenBlock,
        DrivenForkChoice,
        DrivenJunkCounters,
        DrivenReorg,
        DrivenTemplate,
        DrivenTip,
        DriverHealth,
    };

    use super::*;

    /// A chain of heights 0..=tip. Block `h` is `size(h)` bytes of `h as u8`. Counts the block reads it served.
    struct Chain {
        tip: u64,
        floor: Option<u64>,
        size: fn(u64) -> usize,
        reads: AtomicUsize,
        counters: Option<DrivenJunkCounters>,
    }

    impl Chain {
        fn new(tip: u64) -> Self {
            Chain { tip, floor: None, size: |_| 100, reads: AtomicUsize::new(0), counters: None }
        }
    }

    impl ChainModelDriver for Chain {
        fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
            Ok(Some(DrivenTip { height: self.tip, hash: FixedHash::from([self.tip as u8; 32]) }))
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
        fn hash_at(&self, h: u64) -> Result<Option<FixedHash>, DriverError> {
            Ok((h <= self.tip).then(|| FixedHash::from([h as u8; 32])))
        }
        fn block_bytes_at(&self, h: u64) -> Result<Option<Vec<u8>>, DriverError> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            Ok((h >= 1 && h <= self.tip).then(|| vec![h as u8; (self.size)(h)]))
        }
        fn pruning_floor(&self) -> Result<Option<u64>, DriverError> {
            Ok(self.floor)
        }
        fn junk_counters(&self) -> Result<DrivenJunkCounters, DriverError> {
            self.counters.ok_or_else(|| DriverError::Unavailable("no pool".into()))
        }
    }

    fn ask(start_height: u64, end_height: u64) -> tari_rpc::AgcRangeRequest {
        tari_rpc::AgcRangeRequest { start_height, end_height }
    }

    fn driver(c: Chain) -> (Arc<Chain>, Option<Arc<dyn ChainModelDriver>>) {
        let c = Arc::new(c);
        let d: Arc<dyn ChainModelDriver> = c.clone();
        (c, Some(d))
    }

    #[tokio::test]
    async fn a_range_within_the_cap_serves_whole_blocks_with_their_hashes_and_the_tip() {
        let (_, d) = driver(Chain::new(1_000));
        let r = respond_range(d, ask(10, 13)).await.unwrap();
        assert_eq!((r.tip_height, r.max_range, r.pruning_floor, r.next_height), (1_000, MAX_DIGEST_RANGE, 0, 13));
        assert_eq!(r.blocks.iter().map(|b| b.height).collect::<Vec<_>>(), vec![10, 11, 12]);
        assert_eq!(r.blocks[1].hash, vec![11u8; 32]);
        assert_eq!(r.blocks[2].block, vec![12u8; 100]);
        // Clamped to where the chain ends; the next height is the tip plus one. Genesis (height 0) is never served.
        let (_, d) = driver(Chain::new(1_000));
        let past = respond_range(d, ask(999, 1_030)).await.unwrap();
        assert_eq!((past.blocks.len(), past.next_height), (2, 1_001));
        let (_, d) = driver(Chain::new(1_000));
        let from_zero = respond_range(d, ask(0, 3)).await.unwrap();
        assert_eq!(from_zero.blocks.iter().map(|b| b.height).collect::<Vec<_>>(), vec![1, 2]);
        let (_, d) = driver(Chain::new(1_000));
        let tip_only = respond_range(d, ask(5, 5)).await.unwrap();
        assert!(tip_only.blocks.is_empty() && tip_only.tip_height == 1_000, "an empty range is the tip read");
    }

    /// I-10: exactly the cap is served; one block more is refused with its own status and the maximum in the message, never truncated, and the
    /// chain is not read at all (the check is arithmetic).
    #[tokio::test]
    async fn the_cap_is_served_and_the_cap_plus_one_is_refused_without_reading_the_chain() {
        let (_, d) = driver(Chain::new(10_000));
        let at_cap = respond_range(d, ask(5, 5 + MAX_DIGEST_RANGE)).await.unwrap();
        assert_eq!(at_cap.blocks.len() as u64, MAX_DIGEST_RANGE);

        let (c, d) = driver(Chain::new(10_000));
        for (start, end) in [(5, 5 + MAX_DIGEST_RANGE + 1), (0, u64::MAX), (u64::MAX - MAX_DIGEST_RANGE - 1, u64::MAX)] {
            let e = respond_range(d.clone(), ask(start, end)).await.unwrap_err();
            assert_eq!(e.code(), tonic::Code::OutOfRange, "({start}, {end})");
            assert!(e.message().contains(&MAX_DIGEST_RANGE.to_string()), "{}", e.message());
        }
        assert_eq!(c.reads.load(Ordering::SeqCst), 0, "a refused range never reads a block");
    }

    #[tokio::test]
    async fn an_inverted_range_is_invalid_and_a_node_without_the_model_serves_nothing() {
        let (_, d) = driver(Chain::new(5));
        assert_eq!(respond_range(d, ask(10, 9)).await.unwrap_err().code(), tonic::Code::InvalidArgument);
        assert_eq!(respond_range(None, ask(0, 1)).await.unwrap_err().code(), tonic::Code::Unimplemented);
        assert_eq!(respond_health(None).await.unwrap_err().code(), tonic::Code::Unimplemented);
    }

    /// A height below the pruning floor is refused as `not_found` with the floor in the message, never an empty success; from the floor up it is served.
    #[tokio::test]
    async fn a_height_below_the_pruning_floor_names_the_floor_and_is_not_an_empty_success() {
        let (c, d) = driver(Chain { floor: Some(500), ..Chain::new(1_000) });
        let e = respond_range(d.clone(), ask(498, 502)).await.unwrap_err();
        assert_eq!(e.code(), tonic::Code::NotFound);
        assert!(e.message().contains("pruned below 500"), "{}", e.message());
        assert_eq!(c.reads.load(Ordering::SeqCst), 0);
        let ok = respond_range(d, ask(500, 503)).await.unwrap();
        assert_eq!((ok.blocks.len(), ok.pruning_floor), (3, 500));
    }

    /// The byte bound: a page stops before the block that would overflow it (and `next_height` continues there); a block that alone is over the bound
    /// is named in `too_large` and the page goes on past it.
    #[tokio::test]
    async fn a_page_stops_at_the_byte_bound_and_a_block_over_it_is_named_not_served() {
        let big = MAX_DIGEST_RESPONSE_BYTES / 2 + 1;
        let (_, d) = driver(Chain { size: |_| MAX_DIGEST_RESPONSE_BYTES / 2 + 1, ..Chain::new(100) });
        let r = respond_range(d, ask(1, 5)).await.unwrap();
        assert_eq!(r.blocks.len(), 1, "two blocks of {big} bytes do not fit one page");
        assert_eq!(r.next_height, 2, "the next page starts at the first block not served");
        assert!(r.blocks.iter().map(|b| b.block.len()).sum::<usize>() <= MAX_DIGEST_RESPONSE_BYTES);

        let (_, d) = driver(Chain { size: |h| if h == 3 { MAX_DIGEST_RESPONSE_BYTES + 1 } else { 10 }, ..Chain::new(100) });
        let r = respond_range(d, ask(1, 6)).await.unwrap();
        assert_eq!(r.too_large, vec![3]);
        assert_eq!(r.blocks.iter().map(|b| b.height).collect::<Vec<_>>(), vec![1, 2, 4, 5]);
        assert_eq!(r.next_height, 6);
    }

    #[tokio::test]
    async fn past_the_read_bound_the_answer_is_retryable_not_a_verdict() {
        static NONE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(0);
        let (_, d) = driver(Chain::new(5));
        assert_eq!(respond_range_bounded(&NONE, 0, d.clone(), ask(1, 2)).await.unwrap_err().code(), tonic::Code::ResourceExhausted);
        assert_eq!(respond_health_bounded(&NONE, 0, d, || (0, 0)).await.unwrap_err().code(), tonic::Code::ResourceExhausted);
    }

    /// The health read: counters present when the node counts them and ABSENT (never zero) when it does not; the floor and `prunes` follow the driver.
    #[tokio::test]
    async fn health_gives_the_tip_the_floor_and_counters_that_are_absent_when_not_counted() {
        static CALLS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
        let counted = DrivenJunkCounters { failed_proofs: 7, payments_dropped_without_verification: 2, counted_since: 1_700_000_000, ..Default::default() };
        let (_, d) = driver(Chain { counters: Some(counted), floor: Some(40), ..Chain::new(90) });
        let h = respond_health_bounded(&CALLS, 4, d, || (3, 9)).await.unwrap();
        assert_eq!((h.tip_height, h.prunes, h.pruning_floor), (90, true, 40));
        assert_eq!((h.junk_proof_refusals, h.payments_dropped_without_verification, h.counted_since), (Some(7), Some(2), Some(1_700_000_000)));
        assert_eq!((h.full_archive_peers, h.peers_seen), (Some(3), Some(9)));

        let (_, d) = driver(Chain::new(90));
        let h = respond_health_bounded(&CALLS, 4, d, || (0, 0)).await.unwrap();
        assert_eq!((h.prunes, h.pruning_floor), (false, 0));
        assert_eq!((h.junk_proof_refusals, h.payments_dropped_without_verification, h.counted_since), (None, None, None));
    }

    /// Story 16.30: the health route lists EVERY reason, with the node's own counts and the junk defence's three, and a response without the field reads as "not counted".
    #[tokio::test]
    async fn story_16_30_health_carries_a_count_per_reason_and_an_old_response_reads_as_not_counted() {
        let _turn = crate::drop_counters::counter_turn();
        use crate::drop_counters::{self, DropReason};
        static CALLS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
        // A known count per reason: each of the node's reasons moves by a different amount, and the route shows exactly the counter.
        for (k, r) in DropReason::ALL.iter().enumerate() {
            drop_counters::note_n(*r, k as u64 + 1, "test");
        }
        let junk = DrivenJunkCounters {
            payments_dropped_without_verification: 6,
            dropped_peer_over_quota: 1,
            dropped_node_budget: 2,
            dropped_contended_share: 3,
            counted_since: 5,
            ..Default::default()
        };
        let (_, d) = driver(Chain { counters: Some(junk), ..Chain::new(3) });
        let h = respond_health_bounded(&CALLS, 4, d, || (0, 0)).await.unwrap();
        let m = counted(&h).expect("this node counts");
        for r in DropReason::ALL {
            assert_eq!(m.get(r.name()), Some(&drop_counters::count(*r)), "{}", r.name());
        }
        assert_eq!((m["junk.peer_over_quota"], m["junk.node_budget"], m["junk.contended_share"]), (1, 2, 3));
        assert_eq!(m.len(), DropReason::ALL.len() + 3, "every reason is listed, zeros included");
        // A node with no pool cannot count the junk reasons: absent, never zero.
        let (_, d) = driver(Chain::new(3));
        let h = respond_health_bounded(&CALLS, 4, d, || (0, 0)).await.unwrap();
        assert!(!counted(&h).unwrap().contains_key("junk.node_budget"));
        // A response from a node built before this story has no map at all.
        let old = tari_rpc::AgcChainHealthResponse::default();
        assert!(counted(&old).is_none(), "an old response reads as not counted");
    }
}
