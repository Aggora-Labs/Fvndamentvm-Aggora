// Copyright 2026. The AggoraCoin Project
//
// Story 21.18 (D-835): **`GetAgcHeaderRange`, the headers of a range of blocks in the 155 B stripped form**, so a wallet can check that the blocks it
// scanned form one chain from its network's genesis. ADDITIVE and READ-ONLY: it reads headers the node already keeps (the verbs peer header sync uses),
// changes no state and no stored format, and sits in the reachable-surface table (`surface.rs`). It is kept out of the server's trait impl so it is tested
// without building a node. The request is a range of heights and names nothing of the caller's.
//
// ⛔ **I-10 (D-26).** The range has a named maximum (`MAX_AGC_HEADER_RANGE`), checked FIRST by arithmetic alone and refused, never truncated. The node reads the
// front of a kept block, enough for its header, and one request also stops once it has read `MAX_AGC_HEADER_READ_BYTES` (after at least one header: the answer
// then holds fewer headers than asked, and the caller asks again from the next height). Reads draw on the same concurrent-read bound as status reads.
//
// **A pruning node** serves the heights from its pruning floor up and refuses a range that starts below it, `not_found` "pruned below F". (It does hold a
// stripped header for lower blocks, inside its pruned records; this route does not serve those.) The genesis is never served: every build derives its own.
use std::sync::Arc;

use minotari_app_grpc::tari_rpc;
use tari_common::configuration::Network;
use tari_core::chain_storage::chain_model_driver::ChainModelDriver;
use tonic::Status;

use super::{
    agc_blocks::stripped_header_of,
    agc_payments::{busy_reading, status_of, unimplemented, MAX_CONCURRENT_STATUS_CALLS, STATUS_CALLS},
};

/// The widest range of heights one request may span: the wallet's own public-note window, so a scan asks for headers as it asks for blocks. The answer is at
/// most 128 x 155 B, under 20 KB.
pub const MAX_AGC_HEADER_RANGE: u64 = 128;

/// The kept bytes one request reads from disk before it stops (64 MiB). A header read takes the front of a block, so a driver of this node stays far
/// under it over a whole range; it holds whatever a driver says a header cost.
pub const MAX_AGC_HEADER_READ_BYTES: u64 = 64 * 1024 * 1024;

fn pruned_below(floor: u64) -> Status {
    // The wallet reads the floor from the words "pruned below F" at the start.
    Status::not_found(format!("pruned below {floor}: this node serves no header below its pruning floor; ask from {floor} or read another node"))
}

/// `GetAgcHeaderRange`: the headers of `[start_height, end_height)`, as far as the chain reaches.
pub async fn respond(
    driver: Option<Arc<dyn ChainModelDriver>>,
    network: Network,
    request: tari_rpc::AgcHeaderRangeRequest,
) -> Result<tari_rpc::AgcHeaderRangeResponse, Status> {
    respond_bounded(&STATUS_CALLS, MAX_CONCURRENT_STATUS_CALLS, driver, network, request).await
}

async fn respond_bounded(
    calls: &'static tokio::sync::Semaphore,
    bound: usize,
    driver: Option<Arc<dyn ChainModelDriver>>,
    network: Network,
    request: tari_rpc::AgcHeaderRangeRequest,
) -> Result<tari_rpc::AgcHeaderRangeResponse, Status> {
    let driver = driver.ok_or_else(unimplemented)?;
    let (start, end) = (request.start_height, request.end_height);
    if end < start {
        return Err(Status::invalid_argument(format!("the range is inverted: end {end} is below start {start}")));
    }
    // The cap, first, by arithmetic alone: a refusal never depends on the chain or on a permit, and reads nothing.
    if end - start > MAX_AGC_HEADER_RANGE {
        return Err(Status::out_of_range(format!(
            "the range is {} blocks, over the {MAX_AGC_HEADER_RANGE} a single header-range read may span: ask again in pieces",
            end - start
        )));
    }
    if start == 0 {
        return Err(Status::invalid_argument("the genesis header is not served: ask from height 1"));
    }
    let permit = calls.try_acquire().map_err(|_| busy_reading(bound))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        read(driver.as_ref(), network, start, end)
    })
    .await
    .map_err(|e| Status::internal(format!("the header-range task failed: {e}")))?
}

fn read(driver: &dyn ChainModelDriver, network: Network, start: u64, end: u64) -> Result<tari_rpc::AgcHeaderRangeResponse, Status> {
    let tip = driver.tip().map_err(status_of)?.ok_or_else(|| Status::unavailable("the chain has no genesis yet"))?;
    let floor = |driver: &dyn ChainModelDriver| driver.pruning_floor().map_err(status_of).map(|f| f.unwrap_or(0));
    let stop = end.min(tip.height.saturating_add(1));
    let below = floor(driver)?;
    if start < stop && start < below {
        return Err(pruned_below(below));
    }
    let mut headers = Vec::new();
    let mut read = 0u64;
    for h in start..stop {
        if read >= MAX_AGC_HEADER_READ_BYTES {
            break;
        }
        let Some((bytes, cost)) = driver.header_bytes_at(h).map_err(status_of)? else {
            // The pruner may have moved past `h` since the floor was read.
            let now = floor(driver)?;
            return Err(if h < now {
                pruned_below(now)
            } else {
                Status::failed_precondition(format!("this node does not hold the header at height {h}"))
            });
        };
        read = read.saturating_add(cost);
        headers.push(
            stripped_header_of(network, &bytes).ok_or_else(|| Status::internal(format!("the kept header at height {h} does not decode")))?,
        );
    }
    Ok(tari_rpc::AgcHeaderRangeResponse {
        tip_height: tip.height,
        tip_hash: tip.hash.to_vec(),
        max_range: MAX_AGC_HEADER_RANGE,
        headers,
        synced: None,
        tip_age_secs: 0,
    })
}

/// Story 21.13 (D-835): what a lying node says on this route.
#[cfg(feature = "localnet-lying-node")]
pub mod lies {
    use minotari_app_grpc::tari_rpc::AgcHeaderRangeResponse;

    use crate::lying_node::{other_block_hash, FrozenTip};

    /// The tip is named by its other name, as the note reads do. The headers stay true.
    pub fn other_tip_hash(mut r: AgcHeaderRangeResponse) -> AgcHeaderRangeResponse {
        other_block_hash(r.tip_height, &mut r.tip_hash);
        r
    }

    /// The chain ends at the frozen tip: no header above it. `headers[i]` is the header of block `start_height + i`.
    pub fn freeze_tip(mut r: AgcHeaderRangeResponse, start_height: u64, tip: FrozenTip) -> AgcHeaderRangeResponse {
        r.tip_height = tip.height;
        r.tip_hash = tip.hash.to_vec();
        let held = tip.height.saturating_add(1).saturating_sub(start_height);
        r.headers.truncate(usize::try_from(held).unwrap_or(usize::MAX));
        r
    }
}

#[cfg(test)]
mod tests;
