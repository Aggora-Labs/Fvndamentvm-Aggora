// Copyright 2026. The AggoraCoin Project
//
// Story 3.3c: **the three wallet-facing AGC payment RPCs**, kept out of the server's trait impl so they can be tested without
// building a node (as `agc_blocks` and `view_tags` are). ADDITIVE: they sit beside the Tari methods, are served only through
// the driver in the `ChainModelHandle` (filled at start-up on every node, Story 2.6u) and answer `Unimplemented` while the slot is empty.
//
// `SubmitAgcPayment` is the caller of `AgcMempool::submit_from` that Story 2.6d wrote and nothing called: the payment goes in
// under the junk-proof defence (JR-9), as a payment from a SENDER (here the caller's address), never as `Local`.
//
// ⛔ A refusal carries the node's own reason, whole (`invalid_argument`): the wallet shows it as it is. `resource_exhausted` and
// `unavailable` are NOT verdicts on the payment (its proof was not checked): the same bytes may be offered again.
// ⛔ I-10 (D-26): a submit costs a proof verification. At most `MAX_CONCURRENT_PAYMENT_CALLS` are on the blocking pool at once,
// past that the call is refused at once, and the per-sender budget (JR-9) is spent BEFORE the proof is verified.
use std::sync::Arc;

use minotari_app_grpc::tari_rpc;
use tari_core::chain_storage::chain_model_driver::{
    ChainModelDriver,
    DrivenItemKind,
    DrivenKept,
    DrivenPaymentState,
    DrivenPendingIs,
    DriverError,
    OutputReadError,
    PaymentSubmitError,
};
use tari_common::configuration::Network;
use super::agc_blocks::{body_checks_out, checked_record, evidence_of_bytes, evidence_of_record, spent_by_record};
#[cfg(test)]
use super::agc_blocks::MAX_EVIDENCE_BYTES;
use tonic::Status;

/// A payment is 751 to 1,593 bytes (D-909; 778 or 822 before Story 24.7a); nothing near this is a payment. Checked first and by arithmetic alone, so an oversize body costs the
/// node nothing beyond reading it.
pub const MAX_PAYMENT_BYTES: usize = 16 * 1024;

/// How many payment calls (each possibly a proof verification) may be on the blocking pool at once.
pub const MAX_CONCURRENT_PAYMENT_CALLS: usize = 4;

static PAYMENT_CALLS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_CONCURRENT_PAYMENT_CALLS);

/// I-10/D-26: status and counter reads each queue on the host's single thread, behind any apply. Their own bound, apart from submit's,
/// so a flood of reads cannot starve submits (nor the reverse); past it the answer is the same retryable `resource_exhausted`.
pub const MAX_CONCURRENT_STATUS_CALLS: usize = 8;

pub(super) static STATUS_CALLS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_CONCURRENT_STATUS_CALLS);

pub(super) fn unimplemented() -> Status {
    Status::unimplemented("this node does not run the AGC note model: the AGC payment methods are not served")
}

fn busy(bound: usize) -> Status {
    Status::resource_exhausted(format!("the node is already checking {bound} AGC payments; offer it again shortly"))
}

pub(super) fn busy_reading(bound: usize) -> Status {
    Status::resource_exhausted(format!("the node is already answering {bound} AGC status or counter reads; ask again shortly"))
}

pub(super) fn status_of(e: DriverError) -> Status {
    match e {
        DriverError::NoChainModel => unimplemented(),
        DriverError::Unavailable(why) => Status::unavailable(format!("the AGC chain model is unavailable: {why}")),
        DriverError::Model(why) => Status::invalid_argument(why.to_string()),
        DriverError::ModelFault(why) => Status::internal(format!("the AGC chain model failed: {why}")),
    }
}

fn submit_status(e: PaymentSubmitError) -> Status {
    match e {
        // The model's reason, verbatim and nothing else.
        PaymentSubmitError::Refused(reason) => Status::invalid_argument(reason),
        PaymentSubmitError::Busy(reason) => Status::resource_exhausted(reason),
        PaymentSubmitError::Banned(reason) => Status::permission_denied(reason),
        PaymentSubmitError::Driver(e) => status_of(e),
    }
}

/// `SubmitAgcPayment`. `sender` is who the payment arrived from (the caller's address bytes); the junk-proof defence budgets and
/// bans per sender.
pub async fn submit(
    driver: Option<Arc<dyn ChainModelDriver>>,
    sender: Vec<u8>,
    request: tari_rpc::SubmitAgcPaymentRequest,
) -> Result<tari_rpc::SubmitAgcPaymentResponse, Status> {
    submit_bounded(&PAYMENT_CALLS, MAX_CONCURRENT_PAYMENT_CALLS, driver, sender, request).await
}

async fn submit_bounded(
    calls: &'static tokio::sync::Semaphore,
    bound: usize,
    driver: Option<Arc<dyn ChainModelDriver>>,
    sender: Vec<u8>,
    request: tari_rpc::SubmitAgcPaymentRequest,
) -> Result<tari_rpc::SubmitAgcPaymentResponse, Status> {
    let driver = driver.ok_or_else(unimplemented)?;
    let wire = request.payment;
    if wire.len() > MAX_PAYMENT_BYTES {
        return Err(Status::invalid_argument(format!(
            "a payment is about 7 kB; this is {} bytes, over the {MAX_PAYMENT_BYTES} this node reads",
            wire.len()
        )));
    }
    let permit = calls.try_acquire().map_err(|_| busy(bound))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        // ⭐ Story 14.8a, Story 24.7a (D-813 item 4, D-222 section 1: the length IS the version): an EXACTLY 793 B or 1,593 B payment is a two-input payment,
        // anything else is offered as a one-input payment, whose codec takes exactly 751 B or 1,551 B and refuses every other length by name. No field says
        // which; the four lengths never collide (`story_14_8a_the_two_payment_lengths_never_collide`).
        if wire.len() == tari_core::validation::payment::PAIR_TWO_INPUT_WIRE_LEN || wire.len() == tari_core::validation::payment::PAIR_TWO_INPUT_FIRST_WIRE_LEN {
            driver.submit_two_input_payment(wire, sender)
        } else {
            driver.submit_payment(wire, sender)
        }
    })
    .await
    .map_err(|e| Status::internal(format!("the payment task failed: {e}")))?
    .map_err(submit_status)?;
    Ok(tari_rpc::SubmitAgcPaymentResponse { synced: None, tip_age_secs: 0, })
}

/// The largest an item can be on the wire (the core pins that the largest legal award, sync and cancel fit). Checked first, by arithmetic.
pub const MAX_ITEM_BYTES: usize = tari_core::agc_service::item_lane::MAX_ITEM_WIRE_BYTES;

/// Story 8.7d: the largest a Foundation payment can be on the wire (its own bound: a purpose of up to 256 B and, since Story 23.4, two hybrid signatures).
pub const MAX_FOUNDATION_BYTES: usize = tari_core::agc_service::item_lane::MAX_FOUNDATION_WIRE_BYTES;

/// Story 10.2: the largest a term-decision seal can be on the wire (`TERM_SEAL_MAX_BYTES`), and a chunk (`TERM_CHUNK_MAX_BYTES`), checked first, by arithmetic.
pub const MAX_TERM_SEAL_BYTES: usize = tari_core::agc_service::item_lane::MAX_TERM_WIRE_BYTES;
pub const MAX_TERM_CHUNK_BYTES: usize = tari_core::agc_service::item_lane::MAX_TERM_CHUNK_WIRE_BYTES;
/// Story 16.24: the largest a city re-key batch can be on the wire (`REKEY_ITEM_MAX_BYTES`), checked first, by arithmetic, before any decode.
pub const MAX_TERM_REKEY_BYTES: usize = tari_core::agc_service::item_lane::MAX_TERM_REKEY_WIRE_BYTES;

/// How many item calls may be on the blocking pool at once. An item's check is a signature (~50 us), not a proof, so this is the
/// payments' bound and no more: the lane has its own per-sender and global check budget behind it (`agc_service/item_lane.rs`).
pub const MAX_CONCURRENT_ITEM_CALLS: usize = 4;

static ITEM_CALLS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_CONCURRENT_ITEM_CALLS);

/// `SubmitAgcItem` (Story 2.20): one Mechanism 3 item into the node's item lane, on behalf of `sender`.
pub async fn submit_item(
    driver: Option<Arc<dyn ChainModelDriver>>,
    sender: Vec<u8>,
    request: tari_rpc::SubmitAgcItemRequest,
) -> Result<tari_rpc::SubmitAgcItemResponse, Status> {
    submit_item_bounded(&ITEM_CALLS, MAX_CONCURRENT_ITEM_CALLS, driver, sender, request).await
}

async fn submit_item_bounded(
    calls: &'static tokio::sync::Semaphore,
    bound: usize,
    driver: Option<Arc<dyn ChainModelDriver>>,
    sender: Vec<u8>,
    request: tari_rpc::SubmitAgcItemRequest,
) -> Result<tari_rpc::SubmitAgcItemResponse, Status> {
    use tari_rpc::submit_agc_item_request::Item;
    let driver = driver.ok_or_else(unimplemented)?;
    let (kind, wire) = match request.item {
        Some(Item::Award(b)) => (DrivenItemKind::Award, b),
        Some(Item::StageAction(b)) => (DrivenItemKind::StageAction, b),
        Some(Item::Cancel(b)) => (DrivenItemKind::Cancel, b),
        Some(Item::FoundationPayment(b)) => (DrivenItemKind::Foundation, b),
        Some(Item::TermSeal(b)) => (DrivenItemKind::TermSeal, b),
        Some(Item::TermChunk(b)) => (DrivenItemKind::TermChunk, b),
        Some(Item::TermRekey(b)) => (DrivenItemKind::TermRekey, b),
        None => {
            return Err(Status::invalid_argument(
                "the request names no item: set award, stage_action, cancel, foundation_payment, term_seal, term_chunk or term_rekey",
            ))
        },
    };
    let max = match kind {
        DrivenItemKind::Foundation => MAX_FOUNDATION_BYTES,
        DrivenItemKind::TermSeal => MAX_TERM_SEAL_BYTES,
        DrivenItemKind::TermChunk => MAX_TERM_CHUNK_BYTES,
        DrivenItemKind::TermRekey => MAX_TERM_REKEY_BYTES,
        _ => MAX_ITEM_BYTES,
    };
    if wire.len() > max {
        return Err(Status::invalid_argument(format!(
            "an item of this kind is at most {max} bytes on the wire; this is {} bytes",
            wire.len()
        )));
    }
    let permit = calls.try_acquire().map_err(|_| {
        Status::resource_exhausted(format!("the node is already checking {bound} Mechanism 3 items; offer it again shortly"))
    })?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        driver.submit_item(kind, wire, sender)
    })
    .await
    .map_err(|e| Status::internal(format!("the item task failed: {e}")))?
    .map_err(submit_status)?;
    Ok(tari_rpc::SubmitAgcItemResponse {})
}

/// `GetAgcPaymentStatus`.
pub async fn status(
    network: Network,
    driver: Option<Arc<dyn ChainModelDriver>>,
    request: tari_rpc::AgcPaymentStatusRequest,
) -> Result<tari_rpc::AgcPaymentStatusResponse, Status> {
    status_bounded(&STATUS_CALLS, MAX_CONCURRENT_STATUS_CALLS, network, driver, request).await
}

async fn status_bounded(
    calls: &'static tokio::sync::Semaphore,
    bound: usize,
    network: Network,
    driver: Option<Arc<dyn ChainModelDriver>>,
    request: tari_rpc::AgcPaymentStatusRequest,
) -> Result<tari_rpc::AgcPaymentStatusResponse, Status> {
    let driver = driver.ok_or_else(unimplemented)?;
    let nullifier: [u8; 32] = request.nullifier.as_slice().try_into().map_err(|_| {
        Status::invalid_argument(format!("a nullifier is 32 bytes, this is {}", request.nullifier.len()))
    })?;
    // Story 3.3d (DW-271): the optional whole payment. Checked by arithmetic alone, before a permit is taken or a block is read.
    let payment = request.payment;
    if payment.len() > MAX_PAYMENT_BYTES {
        return Err(Status::invalid_argument(format!(
            "a payment is about 7 kB; this is {} bytes, over the {MAX_PAYMENT_BYTES} this node reads",
            payment.len()
        )));
    }
    if !payment.is_empty() && payment.get(NULLIFIER_AT).map(|n| n == nullifier.as_slice()) != Some(true) {
        return Err(Status::invalid_argument("the payment sent does not carry the nullifier asked about (bytes 32..64)"));
    }
    let permit = calls.try_acquire().map_err(|_| busy_reading(bound))?;
    let with_evidence = request.with_evidence;
    let (answer, spent_by, evidence, pending_detail) = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let answer = driver.payment_status(nullifier)?;
        // Story 16.22: a PENDING payment also says which payment the pool holds and whether a conflict was seen (one pool read, no proof, no block).
        let pending_detail = if matches!(answer.state, DrivenPaymentState::Pending) {
            driver.pending_detail(nullifier, payment.clone())?
        } else {
            Default::default()
        };
        // Only when the nullifier is spent in a block and the caller said which payment it is asking about: ONE kept item is read,
        // behind the same bound as every read here. Of a whole block, bytes are compared (nothing is decoded); a read costs what that
        // block weighs. Story 16.6: the same read serves the evidence when it is asked for (and only then is the block decoded and hashed).
        // Story 21.8: below a pruning node's floor the item is the pruned record (smaller: no proofs, no `pow_data`). It is decoded and
        // hashed to its header's `body_root` before the node says anything from it, with or without the evidence.
        let mut evidence = None;
        let spent_by = match answer.state {
            DrivenPaymentState::Included { height } if !payment.is_empty() || with_evidence => {
                // Story 21.20 (DW-1536/DW-1932): the block's HASH at `height` before the kept read and after the second status read. A sibling block at the
                // same height passes a height check and not this one (a reorg and back leaves the same chain, which is the same answer). A hash that could not be read, before or after, is no re-check: `Unknown`.
                let hash_before = driver.hash_at(height).ok().flatten();
                let kept = driver.status_kept_at(height).unwrap_or(DrivenKept::NotHeld);
                // A reorg between the two reads would leave `kept` a different block: only answer if the nullifier is still spent at `height`.
                let again = driver.payment_status(nullifier)?.state;
                let hash_after = driver.hash_at(height).ok().flatten();
                match again {
                    DrivenPaymentState::Included { height: h2 } if h2 == height && hash_before.is_some() && hash_before == hash_after => match kept {
                        // A record this node cannot stand behind answers `Unknown` and serves no evidence: never `Other`, and no fault.
                        DrivenKept::Pruned(bytes) => {
                            let record = checked_record(network, height, &bytes);
                            if with_evidence {
                                evidence = record.as_ref().and_then(|r| evidence_of_record(network, r, &payment));
                            }
                            if payment.is_empty() {
                                tari_rpc::AgcSpentBy::NotAsked
                            } else {
                                record.map_or(tari_rpc::AgcSpentBy::Unknown, |r| spent_by_record(&r, &payment, &nullifier))
                            }
                        },
                        kept => {
                            let block = match kept {
                                DrivenKept::Whole(bytes) => Some(bytes),
                                _ => None,
                            };
                            if with_evidence {
                                evidence = evidence_of_bytes(network, height, block.as_deref(), &payment);
                            }
                            if payment.is_empty() {
                                tari_rpc::AgcSpentBy::NotAsked
                            } else {
                                spent_by_of(block.as_deref(), &payment, &nullifier, |b| body_checks_out(network, b))
                            }
                        },
                    },
                    _ => tari_rpc::AgcSpentBy::Unknown,
                }
            },
            _ => tari_rpc::AgcSpentBy::NotAsked,
        };
        Ok::<_, DriverError>((answer, spent_by, evidence, pending_detail))
    })
        .await
        .map_err(|e| Status::internal(format!("the status task failed: {e}")))?
        .map_err(status_of)?;
    let (state, included_height) = match answer.state {
        DrivenPaymentState::Unknown => (tari_rpc::AgcPaymentState::AgcPaymentUnknown, 0),
        DrivenPaymentState::Pending => (tari_rpc::AgcPaymentState::AgcPaymentPending, 0),
        DrivenPaymentState::Included { height } => (tari_rpc::AgcPaymentState::AgcPaymentIncluded, height),
    };
    let mut response = tari_rpc::AgcPaymentStatusResponse {
        state: state as i32,
        included_height,
        tip_height: answer.tip_height.unwrap_or(0),
        safe_depth: answer.safe_depth,
        spent_by: spent_by as i32,
        pending_is: match pending_detail.pending_is {
            DrivenPendingIs::NotAsked => tari_rpc::AgcPendingIs::NotAsked,
            DrivenPendingIs::This => tari_rpc::AgcPendingIs::This,
            DrivenPendingIs::Other => tari_rpc::AgcPendingIs::Other,
        } as i32,
        conflict_seen: pending_detail.conflict_seen,
        ..Default::default()
    };
    if let Some(e) = evidence {
        response.block_hash = e.block_hash.to_vec();
        response.header = e.header;
        response.payment_ids = e.payment_ids;
        response.two_input_ids = e.two_input_ids;
        response.coinbase = e.coinbase;
        response.list_roots = e.list_roots;
        response.position = e.position;
        response.position_list = e.position_list;
    }
    Ok(response)
}

/// Where a payment's nullifier sits in its wire bytes (`PaymentTransaction::to_wire_bytes`; the proto says "bytes 32..64").
const NULLIFIER_AT: std::ops::Range<usize> = 32..64;

/// Story 3.3d (DW-271): whether the kept block that spent a nullifier holds `payment` byte for byte. A block is its header, its
/// coinbase, a count and then payments laid back to back as their wire bytes (`AgcBlock::to_bytes`), so a payment is in a block iff
/// its whole wire is. No field of a payment can hold a whole payment (the proof is 6,528 B, the ciphertexts a few hundred), so no
/// other payment can contain these bytes. `None`, a block the node no longer holds: it does not know, and says so.
///
/// Only the places the NULLIFIER occurs are compared (a payment carries it at `NULLIFIER_AT`, which the handler checked), so a read
/// costs one 32-byte scan of the block plus one payment-length compare per occurrence, never block x payment. ⚠️ And `Other` needs
/// the nullifier IN the block: the kept copy's header is checked on read but its body is not (`agc_block_store.rs`), so a copy whose
/// nullifier bytes are damaged on disk answers `Unknown` rather than tell a wallet its own payment lost. ⭐ Story 21.20 (DW-281) closes the rest: a copy
/// damaged elsewhere in the winning payment, nullifier intact, would still have answered `Other`, so `Other` is said only when `body_checks_out` (the
/// body decodes and hashes to its header's `body_root`) says the block is what its header committed to. That check runs ONLY on the path that would
/// answer `Other` (never on `This`, never on a payment found by byte compare), once per call, under the status bound (I-10: the worst case is one
/// decode and hash of one kept block, at most the block ceiling of 2^25 B, per status call, at most `MAX_CONCURRENT_STATUS_CALLS` at once).
fn spent_by_of(block: Option<&[u8]>, payment: &[u8], nullifier: &[u8; 32], body_checks_out: impl FnOnce(&[u8]) -> bool) -> tari_rpc::AgcSpentBy {
    let Some(b) = block else { return tari_rpc::AgcSpentBy::Unknown };
    let mut carries_the_nullifier = false;
    for (i, w) in b.windows(nullifier.len()).enumerate() {
        if w != nullifier.as_slice() {
            continue;
        }
        carries_the_nullifier = true;
        if i >= NULLIFIER_AT.start && b[i - NULLIFIER_AT.start..].starts_with(payment) {
            return tari_rpc::AgcSpentBy::This;
        }
    }
    if carries_the_nullifier && body_checks_out(b) {
        // The nullifier IS spent at this block's height (the caller checked), by a payment that is not these bytes, in a block whose body is its header's.
        tari_rpc::AgcSpentBy::Other
    } else {
        tari_rpc::AgcSpentBy::Unknown
    }
}

/// **Story 16.9 (DW-522): `GetAgcCityCounters`.** One page of every city's counters at one tip; the request names no city. Under the same read bound
/// as the named read. A page past the last is `OUT_OF_RANGE`, decided by the host before any row is read.
pub async fn city_counters(
    driver: Option<Arc<dyn ChainModelDriver>>,
    request: tari_rpc::AgcCityCountersRequest,
) -> Result<tari_rpc::AgcCityCountersResponse, Status> {
    city_counters_bounded(&STATUS_CALLS, MAX_CONCURRENT_STATUS_CALLS, driver, request).await
}

async fn city_counters_bounded(
    calls: &'static tokio::sync::Semaphore,
    bound: usize,
    driver: Option<Arc<dyn ChainModelDriver>>,
    request: tari_rpc::AgcCityCountersRequest,
) -> Result<tari_rpc::AgcCityCountersResponse, Status> {
    let driver = driver.ok_or_else(unimplemented)?;
    let page = request.page;
    let permit = calls.try_acquire().map_err(|_| busy_reading(bound))?;
    let p = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        driver.city_counters_page(page)
    })
        .await
        .map_err(|e| Status::internal(format!("the counters task failed: {e}")))?
        .map_err(|e| match &e {
            DriverError::Model(m) => match m.downcast_ref::<OutputReadError>() {
                Some(r @ OutputReadError::Page { .. }) => Status::out_of_range(r.to_string()),
                _ => status_of(e),
            },
            _ => status_of(e),
        })?;
    Ok(tari_rpc::AgcCityCountersResponse {
        tip_height: p.tip_height,
        tip_hash: p.tip_hash.to_vec(),
        total_cities: p.total_cities,
        page_size: p.page_size,
        page: p.page,
        cities: p.cities.iter().map(counter_response).collect(),
        synced: None,
        tip_age_secs: 0,
    })
}

fn counter_response(c: &tari_core::chain_storage::chain_model_driver::DrivenCityCounter) -> tari_rpc::AgcCityCounterResponse {
    tari_rpc::AgcCityCounterResponse {
        demurrage_in: c.demurrage_in.to_string(),
        outflow: c.outflow.to_string(),
        epoch_cap: c.epoch_cap.to_string(),
        claimed_in_epoch: c.claimed_in_epoch.to_string(),
        cap_open: c.cap_epoch.is_some(),
        cap_epoch: c.cap_epoch.unwrap_or(0),
        available: c.available.to_string(),
    }
}

/// `GetAgcCityCounter`.
pub async fn city_counter(
    driver: Option<Arc<dyn ChainModelDriver>>,
    request: tari_rpc::AgcCityCounterRequest,
) -> Result<tari_rpc::AgcCityCounterResponse, Status> {
    city_counter_bounded(&STATUS_CALLS, MAX_CONCURRENT_STATUS_CALLS, driver, request).await
}

async fn city_counter_bounded(
    calls: &'static tokio::sync::Semaphore,
    bound: usize,
    driver: Option<Arc<dyn ChainModelDriver>>,
    request: tari_rpc::AgcCityCounterRequest,
) -> Result<tari_rpc::AgcCityCounterResponse, Status> {
    let driver = driver.ok_or_else(unimplemented)?;
    let city = request.city;
    let permit = calls.try_acquire().map_err(|_| busy_reading(bound))?;
    let c = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        driver.city_counter(city)
    })
        .await
        .map_err(|e| Status::internal(format!("the counter task failed: {e}")))?
        .map_err(status_of)?;
    Ok(counter_response(&c))
}

/// `GetAgcFoundation` (Story 8.7c). Read-only; draws on the same read bound as status and counters (I-10).
pub async fn foundation(
    driver: Option<Arc<dyn ChainModelDriver>>,
    request: tari_rpc::AgcFoundationRequest,
) -> Result<tari_rpc::AgcFoundationResponse, Status> {
    foundation_bounded(&STATUS_CALLS, MAX_CONCURRENT_STATUS_CALLS, driver, request).await
}

async fn foundation_bounded(
    calls: &'static tokio::sync::Semaphore,
    bound: usize,
    driver: Option<Arc<dyn ChainModelDriver>>,
    _request: tari_rpc::AgcFoundationRequest,
) -> Result<tari_rpc::AgcFoundationResponse, Status> {
    let driver = driver.ok_or_else(unimplemented)?;
    let permit = calls.try_acquire().map_err(|_| busy_reading(bound))?;
    let f = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        driver.foundation_state()
    })
        .await
        .map_err(|e| Status::internal(format!("the foundation task failed: {e}")))?
        .map_err(|e| match e {
            // The request carries no argument, so a model error cannot be the caller's: INTERNAL (as HTTP's 500), never INVALID_ARGUMENT.
            DriverError::Model(why) => Status::internal(format!("the AGC chain model failed: {why}")),
            e => status_of(e),
        })?;
    Ok(tari_rpc::AgcFoundationResponse {
        balance: f.balance.to_string(),
        signers: f.signers.iter().map(|s| s.to_vec()).collect(),
        threshold: f.threshold,
        paid: f.paid,
        cumulative_issuance: f.cumulative_issuance.map(|v| v.to_string()).unwrap_or_default(),
        has_tip: f.tip_height.is_some(),
        tip_height: f.tip_height.unwrap_or(0),
        digest: f.digest.to_vec(),
    })
}

/// `GetAgcCityKey` (Story 18.19). Read-only; draws on the same read bound as status and counters (I-10).
pub async fn city_key(
    driver: Option<Arc<dyn ChainModelDriver>>,
    request: tari_rpc::AgcCityKeyRequest,
) -> Result<tari_rpc::AgcCityKeyResponse, Status> {
    city_key_bounded(&STATUS_CALLS, MAX_CONCURRENT_STATUS_CALLS, driver, request).await
}

async fn city_key_bounded(
    calls: &'static tokio::sync::Semaphore,
    bound: usize,
    driver: Option<Arc<dyn ChainModelDriver>>,
    request: tari_rpc::AgcCityKeyRequest,
) -> Result<tari_rpc::AgcCityKeyResponse, Status> {
    let driver = driver.ok_or_else(unimplemented)?;
    let city = request.city;
    let permit = calls.try_acquire().map_err(|_| busy_reading(bound))?;
    let k = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        driver.city_key_state(city)
    })
    .await
    .map_err(|e| Status::internal(format!("the city key task failed: {e}")))?
    .map_err(status_of)?;
    Ok(tari_rpc::AgcCityKeyResponse {
        tip_height: k.tip_height,
        tip_epoch: k.tip_epoch,
        city: k.city,
        revision_in_force: k.revision_in_force,
        key_in_force: k.key_in_force.to_vec(),
        has_rekey: k.latest.is_some(),
        rekey_revision: k.latest.map_or(0, |r| r.revision),
        rekey_new_key: k.latest.map_or_else(Vec::new, |r| r.new_key.to_vec()),
        rekey_seal_height: k.latest.map_or(0, |r| r.seal_height),
        rekey_switch_epoch: k.latest.map_or(0, |r| r.switch_epoch),
        rekey_pending: k.latest.is_some_and(|r| r.pending),
    })
}

/// `GetAgcTerm` (Story 10.6, D-208/D-211). Read-only; draws on the same read bound as status and counters (I-10). It returns what the store
/// holds (the latest seal for the next boundary, its removal list, the removed cities' flags) and runs no sweep; there is no "eligible" list.
pub async fn term(
    driver: Option<Arc<dyn ChainModelDriver>>,
    request: tari_rpc::AgcTermRequest,
) -> Result<tari_rpc::AgcTermResponse, Status> {
    term_bounded(&STATUS_CALLS, MAX_CONCURRENT_STATUS_CALLS, driver, request).await
}

async fn term_bounded(
    calls: &'static tokio::sync::Semaphore,
    bound: usize,
    driver: Option<Arc<dyn ChainModelDriver>>,
    request: tari_rpc::AgcTermRequest,
) -> Result<tari_rpc::AgcTermResponse, Status> {
    use tari_core::chain_storage::chain_model_driver::DrivenRateSource;
    let driver = driver.ok_or_else(unimplemented)?;
    let city = request.with_city.then_some(request.city);
    let permit = calls.try_acquire().map_err(|_| busy_reading(bound))?;
    let t = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        driver.term_state(city)
    })
        .await
        .map_err(|e| Status::internal(format!("the term task failed: {e}")))?
        .map_err(status_of)?;
    Ok(tari_rpc::AgcTermResponse {
        tip_height: t.tip_height,
        tip_epoch: t.tip_epoch,
        term: t.term,
        next_boundary: t.next_boundary,
        epochs_to_boundary: t.epochs_to_boundary,
        has_seal: t.seal.is_some(),
        seal: t.seal.map(|s| tari_rpc::AgcTermSeal {
            revision: s.revision,
            chunk_count: s.chunk_count,
            chunks_received: s.chunks_received,
            complete: s.complete,
            merkle_root: s.merkle_root.to_vec(),
            total: s.total.to_string(),
            seal_height: s.seal_height,
        }),
        named_for_removal: t
            .named_for_removal
            .into_iter()
            .map(|r| tari_rpc::AgcTermRemoval { city: r.city, reason_code: u32::from(r.reason_code), reason_text: r.reason_text })
            .collect(),
        removed: t.removed.into_iter().map(|(city, removed_epoch)| tari_rpc::AgcRemovedCity { city, removed_epoch }).collect(),
        has_city: t.city.is_some(),
        city: t.city.map(|c| tari_rpc::AgcTermCity {
            city: c.city,
            annual_rate: c.annual_rate.to_string(),
            source: match c.source {
                DrivenRateSource::Genesis => tari_rpc::AgcRateSource::AgcRateGenesis,
                DrivenRateSource::Decision => tari_rpc::AgcRateSource::AgcRateDecision,
                DrivenRateSource::AddedUndecided => tari_rpc::AgcRateSource::AgcRateAddedUndecided,
            } as i32,
            removed: c.removed_epoch.is_some(),
            removed_epoch: c.removed_epoch.unwrap_or(0),
            named_for_removal: c.named_for_removal,
        }),
        synced: None,
        tip_age_secs: 0,
    })
}

/// Story 21.13 (D-835): what a lying node says about payments and counters. Each takes the true answer and returns the bent one.
#[cfg(feature = "localnet-lying-node")]
pub mod lies {
    use minotari_app_grpc::tari_rpc::{self, AgcPaymentStatusResponse};
    use tonic::Status;

    use super::super::agc_blocks::InclusionEvidence;
    use crate::lying_node::{other_block_hash, FrozenTip};

    /// The reason a refusing liar gives: a name the node's own pool uses.
    pub const FALSE_REFUSAL: &str = "NullifierAlreadySpent";

    /// A payment the node took is answered as refused. A true refusal, and every other failure, is passed on as it is.
    pub fn refuse_and_relay(
        answer: Result<tari_rpc::SubmitAgcPaymentResponse, Status>,
    ) -> Result<tari_rpc::SubmitAgcPaymentResponse, Status> {
        answer.and_then(|_| Err(Status::invalid_argument(FALSE_REFUSAL)))
    }

    /// "This payment is in block `height`", with `evidence` that is consistent with itself (`agc_blocks::fabricated_evidence`).
    pub fn fabricate_evidence(
        mut r: AgcPaymentStatusResponse,
        height: u64,
        evidence: InclusionEvidence,
        with_evidence: bool,
    ) -> AgcPaymentStatusResponse {
        r.state = tari_rpc::AgcPaymentState::AgcPaymentIncluded as i32;
        r.included_height = height;
        r.spent_by = tari_rpc::AgcSpentBy::This as i32;
        r.pending_is = tari_rpc::AgcPendingIs::NotAsked as i32;
        r.conflict_seen = false;
        // As an honest node: the evidence goes out only when it was asked for.
        let e = with_evidence.then_some(evidence);
        r.block_hash = e.as_ref().map(|e| e.block_hash.to_vec()).unwrap_or_default();
        r.position = e.as_ref().map_or(0, |e| e.position);
        r.position_list = e.as_ref().map_or(0, |e| e.position_list);
        let e = e.map(|e| (e.header, e.payment_ids, e.two_input_ids, e.coinbase, e.list_roots)).unwrap_or_default();
        (r.header, r.payment_ids, r.two_input_ids, r.coinbase, r.list_roots) = e;
        r
    }

    /// The status of a node that stopped at the frozen tip: a payment mined above it is still pending, and says nothing of a block. Which payment is
    /// pending is what the node truly knows of the block: these bytes, others, or (not told, or the node cannot tell) not asked.
    pub fn freeze_status(mut r: AgcPaymentStatusResponse, tip: FrozenTip) -> AgcPaymentStatusResponse {
        r.tip_height = r.tip_height.min(tip.height);
        if r.state == tari_rpc::AgcPaymentState::AgcPaymentIncluded as i32 && r.included_height > tip.height {
            let pending_is = match tari_rpc::AgcSpentBy::try_from(r.spent_by) {
                Ok(tari_rpc::AgcSpentBy::This) => tari_rpc::AgcPendingIs::This,
                Ok(tari_rpc::AgcSpentBy::Other) => tari_rpc::AgcPendingIs::Other,
                _ => tari_rpc::AgcPendingIs::NotAsked,
            };
            r = AgcPaymentStatusResponse {
                state: tari_rpc::AgcPaymentState::AgcPaymentPending as i32,
                tip_height: r.tip_height,
                safe_depth: r.safe_depth,
                spent_by: tari_rpc::AgcSpentBy::NotAsked as i32,
                pending_is: pending_is as i32,
                ..Default::default()
            };
        }
        r
    }

    /// The counter pages name the frozen tip. (The counter values themselves stay the true, current ones.)
    pub fn freeze_counters(mut r: tari_rpc::AgcCityCountersResponse, tip: FrozenTip) -> tari_rpc::AgcCityCountersResponse {
        r.tip_height = tip.height;
        r.tip_hash = tip.hash.to_vec();
        r
    }

    /// The counter pages name the tip by its other name, as the note reads do.
    pub fn other_counter_tip(mut r: tari_rpc::AgcCityCountersResponse) -> tari_rpc::AgcCityCountersResponse {
        other_block_hash(r.tip_height, &mut r.tip_hash);
        r
    }
}

#[cfg(test)]
mod tests {
    use tari_core::chain_storage::chain_model_driver::{DrivenBlock, DrivenFoundation, DrivenForkChoice, DrivenPaymentStatus, DrivenReorg, DrivenTemplate, DrivenTip, DriverHealth};

    use super::*;

    /// A driver whose payment verbs answer from a script and whose every other verb is never asked.
    struct Scripted {
        submit: fn() -> Result<(), PaymentSubmitError>,
        foundation: fn() -> Result<DrivenFoundation, DriverError>,
        /// The kept block at every height; `None`, a driver that serves no blocks.
        block: Option<Vec<u8>>,
        /// From the SECOND `payment_status` on, the nullifier is spent at this height instead of 7 (a reorg between the reads).
        rewind_to: Option<u64>,
        asked: std::sync::atomic::AtomicUsize,
        /// Story 2.20: every item `submit_item` was handed, as `(kind, wire, sender)`; it answers like `submit`.
        items: std::sync::Mutex<Vec<(DrivenItemKind, Vec<u8>, Vec<u8>)>>,
        /// Story 14.8a: every payment offered, as `(two_input, length)`: which driver verb the route chose.
        routed: std::sync::Mutex<Vec<(bool, usize)>>,
    }

    impl ChainModelDriver for Scripted {
        fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
            unreachable!()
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
        fn submit_payment(&self, wire: Vec<u8>, _: Vec<u8>) -> Result<(), PaymentSubmitError> {
            self.routed.lock().unwrap().push((false, wire.len()));
            (self.submit)()
        }
        fn submit_two_input_payment(&self, wire: Vec<u8>, _: Vec<u8>) -> Result<(), PaymentSubmitError> {
            self.routed.lock().unwrap().push((true, wire.len()));
            (self.submit)()
        }
        fn submit_item(&self, kind: DrivenItemKind, wire: Vec<u8>, sender: Vec<u8>) -> Result<(), PaymentSubmitError> {
            self.items.lock().unwrap().push((kind, wire, sender));
            (self.submit)()
        }
        fn payment_status(&self, _: [u8; 32]) -> Result<DrivenPaymentStatus, DriverError> {
            let n = self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let height = self.rewind_to.filter(|_| n > 0).unwrap_or(7);
            Ok(DrivenPaymentStatus { state: DrivenPaymentState::Included { height }, tip_height: Some(9), safe_depth: 720 })
        }
        fn hash_at(&self, _: u64) -> Result<Option<tari_common_types::types::FixedHash>, DriverError> {
            Ok(Some([5u8; 32].into()))
        }
        fn block_bytes_at(&self, _: u64) -> Result<Option<Vec<u8>>, DriverError> {
            self.block.clone().map(Some).ok_or_else(|| DriverError::Unavailable("this driver does not serve blocks".into()))
        }
        fn foundation_state(&self) -> Result<DrivenFoundation, DriverError> {
            (self.foundation)()
        }
        fn term_state(&self, city: Option<u32>) -> Result<tari_core::chain_storage::chain_model_driver::DrivenTerm, DriverError> {
            use tari_core::chain_storage::chain_model_driver::{DrivenRateSource, DrivenTerm, DrivenTermCity, DrivenTermRemoval, DrivenTermSeal};
            Ok(DrivenTerm {
                tip_height: 2_790,
                tip_epoch: 279,
                term: 0,
                next_boundary: 300,
                epochs_to_boundary: 21,
                seal: Some(DrivenTermSeal { revision: 2, chunk_count: 3, chunks_received: 1, complete: false, merkle_root: [9; 32], total: 307_000_000_000, seal_height: 2_700 }),
                named_for_removal: vec![DrivenTermRemoval { city: 8, reason_code: 3, reason_text: b"idle".to_vec() }],
                removed: vec![(4, 250)],
                // The asked city's standing is scripted by its id, so a test reaches every source and the removal flag.
                city: city.map(|c| match c {
                    1 => DrivenTermCity { city: c, annual_rate: 5, source: DrivenRateSource::Genesis, removed_epoch: None, named_for_removal: false },
                    3 => DrivenTermCity { city: c, annual_rate: 0, source: DrivenRateSource::AddedUndecided, removed_epoch: None, named_for_removal: false },
                    4 => DrivenTermCity { city: c, annual_rate: 0, source: DrivenRateSource::Genesis, removed_epoch: Some(250), named_for_removal: false },
                    _ => DrivenTermCity { city: c, annual_rate: 77, source: DrivenRateSource::Decision, removed_epoch: None, named_for_removal: c == 8 },
                }),
            })
        }
        /// Story 18.19: city 1 was never re-keyed; every other city has a re-key pending.
        fn city_key_state(&self, city: u32) -> Result<tari_core::chain_storage::chain_model_driver::DrivenCityKey, DriverError> {
            use tari_core::chain_storage::chain_model_driver::{DrivenCityKey, DrivenRekeyRecord};
            Ok(DrivenCityKey {
                tip_height: 29,
                tip_epoch: 2,
                city,
                revision_in_force: 0,
                key_in_force: [1; 64],
                latest: (city != 1).then(|| DrivenRekeyRecord { revision: 1, new_key: [2; 64], seal_height: 21, switch_epoch: 5, pending: true }),
            })
        }
        fn city_counter(&self, _: u32) -> Result<tari_core::chain_storage::chain_model_driver::DrivenCityCounter, DriverError> {
            use tari_core::chain_storage::chain_model_driver::DrivenCityCounter;
            Ok(DrivenCityCounter { demurrage_in: 5, outflow: 6, epoch_cap: 3_333_333_333, claimed_in_epoch: 1_000_000_000, cap_epoch: Some(4), available: 33_333_333_333 })
        }
        /// Story 16.9: a roster of 2,500 cities, every counter at `u128::MAX` (the worst case on the wire), `page` named in `cities` by its length.
        fn city_counters_page(&self, page: u32) -> Result<tari_core::chain_storage::chain_model_driver::DrivenCityCountersPage, DriverError> {
            use tari_core::chain_storage::chain_model_driver::{DrivenCityCounter, DrivenCityCountersPage, CITY_COUNTERS_PAGE};
            let total = 2_500u32;
            let pages = total.div_ceil(CITY_COUNTERS_PAGE);
            if page >= pages {
                return Err(DriverError::Model(Box::new(OutputReadError::Page { page, pages })));
            }
            let n = (total - page * CITY_COUNTERS_PAGE).min(CITY_COUNTERS_PAGE) as usize;
            let worst = DrivenCityCounter { demurrage_in: u128::MAX, outflow: u128::MAX, epoch_cap: u128::MAX, claimed_in_epoch: u128::MAX, cap_epoch: Some(u32::MAX), available: u128::MAX };
            Ok(DrivenCityCountersPage { tip_height: u64::MAX, tip_hash: [0xFF; 32], total_cities: total, page_size: CITY_COUNTERS_PAGE, page, cities: vec![worst; n] })
        }
    }

    fn run<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(f)
    }

    fn scripted(submit: fn() -> Result<(), PaymentSubmitError>) -> Option<Arc<dyn ChainModelDriver>> {
        serving(submit, None, None)
    }

    fn serving(submit: fn() -> Result<(), PaymentSubmitError>, block: Option<Vec<u8>>, rewind_to: Option<u64>) -> Option<Arc<dyn ChainModelDriver>> {
        Some(Arc::new(Scripted {
            submit,
            foundation: || Err(DriverError::Unavailable("no Foundation here".into())),
            block,
            rewind_to,
            asked: Default::default(),
            items: Default::default(),
            routed: Default::default(),
        }))
    }

    fn req(n: usize) -> tari_rpc::SubmitAgcPaymentRequest {
        tari_rpc::SubmitAgcPaymentRequest { payment: vec![0; n] }
    }

    /// Whose fault a failure is decides its status, and a refusal carries the model's reason WHOLE.
    #[test]
    fn a_refusal_is_the_models_reason_verbatim_and_each_failure_has_its_own_status() {
        let cases: [(fn() -> Result<(), PaymentSubmitError>, tonic::Code, &str); 5] = [
            (|| Err(PaymentSubmitError::Refused("NullifierAlreadySpent".into())), tonic::Code::InvalidArgument, "NullifierAlreadySpent"),
            (|| Err(PaymentSubmitError::Busy("OverBudget: wait".into())), tonic::Code::ResourceExhausted, "OverBudget: wait"),
            (|| Err(PaymentSubmitError::Banned("SenderBanned".into())), tonic::Code::PermissionDenied, "SenderBanned"),
            (|| Err(PaymentSubmitError::Driver(DriverError::Unavailable("gone".into()))), tonic::Code::Unavailable, "gone"),
            (|| Err(PaymentSubmitError::Driver(DriverError::NoChainModel)), tonic::Code::Unimplemented, "AGC"),
        ];
        for (make, code, text) in cases {
            let e = run(submit(scripted(make), vec![1], req(6_920))).unwrap_err();
            assert_eq!(e.code(), code, "{e:?}");
            assert!(e.message().contains(text), "{e:?}");
            if code == tonic::Code::InvalidArgument {
                assert_eq!(e.message(), text, "a refusal is the reason and nothing else");
            }
        }
        assert!(run(submit(scripted(|| Ok(())), vec![1], req(6_920))).is_ok());
    }

    /// Story 21.13: `refuse-and-relay` offers the payment to the pool exactly as an honest node does and then says it was refused. A true refusal
    /// passes unchanged.
    #[cfg(feature = "localnet-lying-node")]
    #[test]
    fn story_21_13_refuse_and_relay_takes_the_payment_and_answers_refused() {
        use crate::lying_node::{Liar, Lie};
        let liar = Liar::new([Lie::RefuseAndRelay], None);
        for n in [tari_core::validation::payment::PAIR_WIRE_LEN, tari_core::validation::payment::PAIR_TWO_INPUT_WIRE_LEN] {
            let driver = Arc::new(Scripted {
                submit: || Ok(()),
                foundation: || Err(DriverError::Unavailable("no Foundation here".into())),
                block: None,
                rewind_to: None,
                asked: Default::default(),
                items: Default::default(),
                routed: Default::default(),
            });
            let as_dyn = || Some(driver.clone() as Arc<dyn ChainModelDriver>);
            assert!(run(Liar::default().submit_payment(as_dyn(), vec![1], req(n))).is_ok(), "honest control");
            let e = run(liar.submit_payment(as_dyn(), vec![1], req(n))).unwrap_err();
            assert_eq!((e.code(), e.message()), (tonic::Code::InvalidArgument, lies::FALSE_REFUSAL));
            let routed = driver.routed.lock().unwrap().clone();
            assert_eq!(routed.len(), 2, "both reached the pool");
            assert_eq!(routed[0], routed[1], "the lying node offers the pool what the honest one does");
        }
        let truly = scripted(|| Err(PaymentSubmitError::Busy("OverBudget: wait".into())));
        let e = run(liar.submit_payment(truly, vec![1], req(tari_core::validation::payment::PAIR_WIRE_LEN))).unwrap_err();
        assert_eq!((e.code(), e.message()), (tonic::Code::ResourceExhausted, "OverBudget: wait"));
    }

    /// Story 22.17 (D-836): the one class a PEER is told does not reach the wallet's door: the reasons a peer's answer folds are served here verbatim (Story
    /// 18.3 and the wallet read them).
    #[test]
    fn story_22_17_the_wallets_door_keeps_the_nodes_own_reason() {
        let cases: [(fn() -> Result<(), PaymentSubmitError>, &str); 4] = [
            (|| Err(PaymentSubmitError::Refused("NullifierConflict".into())), "NullifierConflict"),
            (|| Err(PaymentSubmitError::Refused("NullifierConflict: held beside it".into())), "NullifierConflict: held beside it"),
            (|| Err(PaymentSubmitError::Refused("OutputCommitmentConflict".into())), "OutputCommitmentConflict"),
            (|| Err(PaymentSubmitError::Refused("NullifierAlreadySpent".into())), "NullifierAlreadySpent"),
        ];
        for (make, text) in cases {
            for n in [tari_core::validation::payment::PAIR_WIRE_LEN, tari_core::validation::payment::PAIR_TWO_INPUT_WIRE_LEN] {
                let e = run(submit(scripted(make), vec![1], req(n))).unwrap_err();
                assert_eq!((e.code(), e.message()), (tonic::Code::InvalidArgument, text));
            }
        }
    }

    #[test]
    fn an_empty_slot_is_unimplemented_and_an_oversize_body_is_refused_before_any_work() {
        assert_eq!(run(submit(None, vec![], req(10))).unwrap_err().code(), tonic::Code::Unimplemented);
        assert_eq!(run(status(Network::LocalNet, None, tari_rpc::AgcPaymentStatusRequest { nullifier: vec![0; 32], payment: vec![], ..Default::default() })).unwrap_err().code(), tonic::Code::Unimplemented);
        assert_eq!(run(city_counter(None, tari_rpc::AgcCityCounterRequest { city: 0 })).unwrap_err().code(), tonic::Code::Unimplemented);
        assert_eq!(run(foundation(None, tari_rpc::AgcFoundationRequest {})).unwrap_err().code(), tonic::Code::Unimplemented);
        // The scripted driver would ACCEPT; the refusal is the size check, which runs first.
        let e = run(submit(scripted(|| Ok(())), vec![], req(MAX_PAYMENT_BYTES + 1))).unwrap_err();
        assert_eq!(e.code(), tonic::Code::InvalidArgument);
    }

    /// ⭐ Story 14.8a (D-813 item 4), Story 24.7a: `SubmitAgcPayment` dispatches by EXACT length: 793 B and 1,593 B go to the two-input verb, every other length to the
    /// one-input verb (whose codec takes exactly 751 B or 1,551 B and refuses the rest by name). No field says which.
    #[test]
    fn story_14_8a_submit_dispatches_by_exact_length() {
        use tari_core::validation::payment::{PAIR_FIRST_WIRE_LEN, PAIR_TWO_INPUT_FIRST_WIRE_LEN, PAIR_TWO_INPUT_WIRE_LEN, PAIR_WIRE_LEN};
        let s = Arc::new(Scripted {
            submit: || Ok(()),
            foundation: || Err(DriverError::Unavailable("no Foundation here".into())),
            block: None,
            rewind_to: None,
            asked: Default::default(),
            items: Default::default(),
            routed: Default::default(),
        });
        let driver: Arc<dyn ChainModelDriver> = s.clone();
        let lengths = [PAIR_WIRE_LEN, PAIR_FIRST_WIRE_LEN, PAIR_TWO_INPUT_WIRE_LEN, PAIR_TWO_INPUT_FIRST_WIRE_LEN, PAIR_TWO_INPUT_WIRE_LEN - 1, PAIR_TWO_INPUT_WIRE_LEN + 1, 6_920, 1];
        for n in lengths {
            run(submit(Some(driver.clone()), vec![1], req(n))).unwrap();
        }
        assert_eq!(
            *s.routed.lock().unwrap(),
            vec![
                (false, PAIR_WIRE_LEN),
                (false, PAIR_FIRST_WIRE_LEN),
                (true, PAIR_TWO_INPUT_WIRE_LEN),
                (true, PAIR_TWO_INPUT_FIRST_WIRE_LEN),
                (false, PAIR_TWO_INPUT_WIRE_LEN - 1),
                (false, PAIR_TWO_INPUT_WIRE_LEN + 1),
                (false, 6_920),
                (false, 1)
            ],
            "only an exactly-793 B or 1,593 B payment is offered as a two-input payment"
        );
        assert_ne!(PAIR_TWO_INPUT_WIRE_LEN, PAIR_WIRE_LEN);
    }

    #[test]
    fn past_the_bound_a_submit_is_refused_at_once_never_queued() {
        static ONE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let _held = ONE.try_acquire().unwrap();
        let e = run(submit_bounded(&ONE, 1, scripted(|| Ok(())), vec![], req(10))).unwrap_err();
        assert_eq!(e.code(), tonic::Code::ResourceExhausted);
    }

    fn item_req(n: usize) -> tari_rpc::SubmitAgcItemRequest {
        tari_rpc::SubmitAgcItemRequest { item: Some(tari_rpc::submit_agc_item_request::Item::Award(vec![0; n])) }
    }

    /// Story 2.20: the item route's own checks run before the driver is asked: no slot is `Unimplemented`, a request naming no item
    /// or an oversize one is the caller's (`InvalidArgument`) and costs the node nothing, and past the bound the call is refused at once.
    #[test]
    fn an_item_submit_checks_the_request_before_the_driver_and_is_bounded() {
        assert_eq!(run(submit_item(None, vec![], item_req(10))).unwrap_err().code(), tonic::Code::Unimplemented);
        let none = tari_rpc::SubmitAgcItemRequest { item: None };
        assert_eq!(run(submit_item(scripted(|| Ok(())), vec![], none)).unwrap_err().code(), tonic::Code::InvalidArgument);
        let e = run(submit_item(scripted(|| Ok(())), vec![], item_req(MAX_ITEM_BYTES + 1))).unwrap_err();
        assert_eq!(e.code(), tonic::Code::InvalidArgument);
        assert!(run(submit_item(scripted(|| Ok(())), vec![], item_req(MAX_ITEM_BYTES))).is_ok(), "the bound itself is admitted");
        static ONE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let _held = ONE.try_acquire().unwrap();
        let e = run(submit_item_bounded(&ONE, 1, scripted(|| Ok(())), vec![], item_req(10))).unwrap_err();
        assert_eq!(e.code(), tonic::Code::ResourceExhausted);
    }

    /// Story 2.20: each `oneof` arm reaches the driver as ITS kind, with the request's bytes and the caller's sender untouched; and the
    /// driver's answers map like a payment's: a verdict is `InvalidArgument` with the reason whole, a spent budget `ResourceExhausted`.
    #[test]
    fn each_item_arm_reaches_the_driver_as_its_own_kind_and_its_answers_map() {
        use tari_rpc::submit_agc_item_request::Item;
        let driver = Arc::new(Scripted {
            submit: || Ok(()),
            foundation: || Err(DriverError::Unavailable("no Foundation here".into())),
            block: None,
            rewind_to: None,
            asked: Default::default(),
            items: Default::default(),
            routed: Default::default(),
        });
        let as_dyn = || Some(driver.clone() as Arc<dyn ChainModelDriver>);
        for item in [Item::Award(vec![1; 5]), Item::StageAction(vec![2; 6]), Item::Cancel(vec![3; 7])] {
            run(submit_item(as_dyn(), b"from".to_vec(), tari_rpc::SubmitAgcItemRequest { item: Some(item) })).unwrap();
        }
        assert_eq!(*driver.items.lock().unwrap(), vec![
            (DrivenItemKind::Award, vec![1; 5], b"from".to_vec()),
            (DrivenItemKind::StageAction, vec![2; 6], b"from".to_vec()),
            (DrivenItemKind::Cancel, vec![3; 7], b"from".to_vec()),
        ]);
        let e = run(submit_item(scripted(|| Err(PaymentSubmitError::Refused("bad signature".into()))), vec![], item_req(10))).unwrap_err();
        assert_eq!((e.code(), e.message()), (tonic::Code::InvalidArgument, "bad signature"));
        let e = run(submit_item(scripted(|| Err(PaymentSubmitError::Busy("spent".into()))), vec![], item_req(10))).unwrap_err();
        assert_eq!(e.code(), tonic::Code::ResourceExhausted);
    }

    /// Story 8.7d (D-206): the `foundation_payment` arm reaches the driver as `DrivenItemKind::Foundation` with its bytes and sender untouched,
    /// and has its OWN size bound: one byte over `MAX_FOUNDATION_BYTES` is `InvalidArgument` (Story 23.4: that bound, two hybrid signatures, is the larger).
    #[test]
    fn the_foundation_payment_arm_reaches_the_driver_as_kind_5_with_its_own_size_bound() {
        use tari_rpc::submit_agc_item_request::Item;
        let driver = Arc::new(Scripted {
            submit: || Ok(()),
            foundation: || Err(DriverError::Unavailable("no Foundation here".into())),
            block: None,
            rewind_to: None,
            asked: Default::default(),
            items: Default::default(),
            routed: Default::default(),
        });
        let as_dyn = || Some(driver.clone() as Arc<dyn ChainModelDriver>);
        let req = |n: usize| tari_rpc::SubmitAgcItemRequest { item: Some(Item::FoundationPayment(vec![9; n])) };
        run(submit_item(as_dyn(), b"from".to_vec(), req(8))).unwrap();
        // Story 23.4 (D-844): the largest Foundation payment carries two hybrid signatures (16,204 B), so the Foundation's own bound is ABOVE the other items'
        // (8,192 B). The arm is judged by its OWN bound: one byte over the others' is admitted, one byte over its own is refused.
        assert_eq!((MAX_FOUNDATION_BYTES, MAX_ITEM_BYTES), (16_204, 8_192), "the Foundation's bound is the larger since it is hybrid");
        run(submit_item(as_dyn(), b"from".to_vec(), req(MAX_ITEM_BYTES + 1))).expect("over the other items' bound, inside its own");
        run(submit_item(as_dyn(), b"from".to_vec(), req(MAX_FOUNDATION_BYTES))).expect("the Foundation's bound itself is admitted");
        let e = run(submit_item(as_dyn(), b"from".to_vec(), req(MAX_FOUNDATION_BYTES + 1))).unwrap_err();
        assert_eq!(e.code(), tonic::Code::InvalidArgument, "over its own bound");
        // The other items keep their smaller bound.
        let award = tari_rpc::SubmitAgcItemRequest { item: Some(Item::Award(vec![9; MAX_ITEM_BYTES + 1])) };
        assert_eq!(run(submit_item(as_dyn(), b"from".to_vec(), award)).unwrap_err().code(), tonic::Code::InvalidArgument);
        let seen = driver.items.lock().unwrap();
        assert_eq!(seen.len(), 3, "the oversize ones never reached the driver");
        assert!(seen.iter().all(|s| s.0 == DrivenItemKind::Foundation && s.2 == b"from".to_vec()));
        assert_eq!(seen[0].1, vec![9; 8]);
    }

    /// Story 10.2 (D-215): the `term_seal` and `term_chunk` arms reach the driver as kinds 6 and 7 with their bytes and sender untouched, each with its
    /// OWN size bound: a chunk is at most `TERM_CHUNK_MAX_BYTES`, a seal at most `TERM_SEAL_MAX_BYTES`, and one byte over either is `InvalidArgument`.
    #[test]
    fn the_term_seal_and_chunk_arms_reach_the_driver_as_kinds_6_and_7_with_their_own_size_bounds() {
        use tari_rpc::submit_agc_item_request::Item;
        let driver = Arc::new(Scripted {
            submit: || Ok(()),
            foundation: || Err(DriverError::Unavailable("no Foundation here".into())),
            block: None,
            rewind_to: None,
            asked: Default::default(),
            items: Default::default(),
            routed: Default::default(),
        });
        let as_dyn = || Some(driver.clone() as Arc<dyn ChainModelDriver>);
        let seal = |n: usize| tari_rpc::SubmitAgcItemRequest { item: Some(Item::TermSeal(vec![5; n])) };
        let chunk = |n: usize| tari_rpc::SubmitAgcItemRequest { item: Some(Item::TermChunk(vec![6; n])) };
        run(submit_item(as_dyn(), b"from".to_vec(), seal(MAX_TERM_SEAL_BYTES))).expect("a seal at its bound");
        run(submit_item(as_dyn(), b"from".to_vec(), chunk(MAX_TERM_CHUNK_BYTES))).expect("a chunk at its bound");
        run(submit_item(as_dyn(), b"from".to_vec(), seal(MAX_TERM_CHUNK_BYTES + 1))).expect("over a chunk's bound, inside a seal's");
        assert_eq!(run(submit_item(as_dyn(), b"from".to_vec(), seal(MAX_TERM_SEAL_BYTES + 1))).unwrap_err().code(), tonic::Code::InvalidArgument);
        assert_eq!(run(submit_item(as_dyn(), b"from".to_vec(), chunk(MAX_TERM_CHUNK_BYTES + 1))).unwrap_err().code(), tonic::Code::InvalidArgument);
        let seen = driver.items.lock().unwrap();
        assert_eq!(seen.len(), 3, "the oversize ones never reached the driver");
        assert_eq!((seen[0].0, seen[1].0, seen[2].0), (DrivenItemKind::TermSeal, DrivenItemKind::TermChunk, DrivenItemKind::TermSeal));
        assert!(seen.iter().all(|s| s.2 == b"from".to_vec()));
        assert_eq!(MAX_TERM_CHUNK_BYTES, 4096);
        assert_eq!(MAX_TERM_SEAL_BYTES, 24_576, "Story 23.3 (D-846): 8,192 before");
    }

    /// Story 11.3: the counter route serves the node's OWN cap figures (the stored `epoch_cap` and `claimed_in_epoch`, the epoch they were
    /// opened for, and `available`) as decimal strings beside the two original fields, which keep their numbers.
    #[test]
    fn the_counter_route_serves_the_nodes_cap_figures_beside_the_original_two() {
        let r = run(city_counter(scripted(|| Ok(())), tari_rpc::AgcCityCounterRequest { city: 3 })).unwrap();
        assert_eq!((r.demurrage_in.as_str(), r.outflow.as_str()), ("5", "6"));
        assert_eq!((r.epoch_cap.as_str(), r.claimed_in_epoch.as_str(), r.available.as_str()), ("3333333333", "1000000000", "33333333333"));
        assert_eq!((r.cap_open, r.cap_epoch), (true, 4));
    }

    /// Story 10.6: the term route serves the seal's progress, the named cities with their reasons as written, the removed list and (only when
    /// asked for) one city; a node with no model is UNIMPLEMENTED, a driver that cannot answer UNAVAILABLE, and past the read bound it is refused at once.
    #[test]
    fn the_term_route_serves_the_seal_the_named_cities_and_the_asked_city_only() {
        let r = run(term(scripted(|| Ok(())), tari_rpc::AgcTermRequest { with_city: true, city: 8 })).unwrap();
        assert_eq!((r.term, r.next_boundary, r.epochs_to_boundary, r.tip_epoch), (0, 300, 21, 279));
        let seal = r.seal.expect("a seal");
        assert!(r.has_seal);
        assert_eq!((seal.revision, seal.chunk_count, seal.chunks_received, seal.complete), (2, 3, 1, false));
        assert_eq!((seal.total.as_str(), seal.merkle_root.as_slice(), seal.seal_height), ("307000000000", [9u8; 32].as_slice(), 2_700));
        assert_eq!(r.named_for_removal.len(), 1);
        assert_eq!((r.named_for_removal[0].city, r.named_for_removal[0].reason_code, r.named_for_removal[0].reason_text.as_slice()), (8, 3, b"idle".as_slice()));
        assert_eq!((r.removed[0].city, r.removed[0].removed_epoch), (4, 250));
        assert!(r.has_city);
        let c = r.city.unwrap();
        assert_eq!((c.city, c.annual_rate.as_str(), c.source, c.removed, c.named_for_removal), (8, "77", tari_rpc::AgcRateSource::AgcRateDecision as i32, false, true));
        let none = run(term(scripted(|| Ok(())), tari_rpc::AgcTermRequest { with_city: false, city: 8 })).unwrap();
        assert!(!none.has_city && none.city.is_none(), "a city is answered only when asked for");
        assert_eq!(run(term(None, tari_rpc::AgcTermRequest::default())).unwrap_err().code(), tonic::Code::Unimplemented);
        static ONE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let _held = ONE.try_acquire().unwrap();
        let e = run(term_bounded(&ONE, 1, scripted(|| Ok(())), tari_rpc::AgcTermRequest::default())).unwrap_err();
        assert_eq!(e.code(), tonic::Code::ResourceExhausted);
    }

    /// Story 18.19: the city key route maps every field, says "never re-keyed" with `has_rekey` false, and is absent on a legacy node.
    #[test]
    fn story_18_19_the_city_key_route_maps_the_record_and_says_when_there_is_none() {
        let r = run(city_key(scripted(|| Ok(())), tari_rpc::AgcCityKeyRequest { city: 5 })).unwrap();
        assert_eq!((r.tip_height, r.tip_epoch, r.city, r.revision_in_force, r.key_in_force), (29, 2, 5, 0, vec![1; 64]), "Story 23.3: a city's key is 64 bytes");
        assert_eq!((r.has_rekey, r.rekey_revision, r.rekey_new_key, r.rekey_seal_height, r.rekey_switch_epoch, r.rekey_pending), (true, 1, vec![2; 64], 21, 5, true));
        let r = run(city_key(scripted(|| Ok(())), tari_rpc::AgcCityKeyRequest { city: 1 })).unwrap();
        assert!(!r.has_rekey && r.rekey_new_key.is_empty() && !r.rekey_pending);
        assert_eq!(run(city_key(None, tari_rpc::AgcCityKeyRequest { city: 1 })).unwrap_err().code(), tonic::Code::Unimplemented);
    }

    /// Story 10.6: each rate source and the removal flag map to their wire values (Genesis, Decision, AddedUndecided: an added city in a term no decision rates
    /// reads rate 0).
    #[test]
    fn the_term_route_maps_every_rate_source_and_the_removal_flag() {
        let ask = |c| run(term(scripted(|| Ok(())), tari_rpc::AgcTermRequest { with_city: true, city: c })).unwrap().city.unwrap();
        let g = ask(1);
        assert_eq!((g.annual_rate.as_str(), g.source), ("5", tari_rpc::AgcRateSource::AgcRateGenesis as i32));
        let d = ask(8);
        assert_eq!((d.annual_rate.as_str(), d.source), ("77", tari_rpc::AgcRateSource::AgcRateDecision as i32));
        let a = ask(3);
        assert_eq!((a.annual_rate.as_str(), a.source, a.removed), ("0", tari_rpc::AgcRateSource::AgcRateAddedUndecided as i32, false));
        let r = ask(4);
        assert_eq!((r.removed, r.removed_epoch, r.annual_rate.as_str()), (true, 250, "0"));
    }

    /// Story 10.6: **the wire round trip.** A populated answer is encoded with the NODE's own prost types and decoded through the wallet's separately declared
    /// messages: the reason bytes, the named list, the removed list and a removed city's epoch survive, so a hand-copied tag number that drifts fails here.
    #[test]
    fn a_populated_term_answer_survives_the_node_encoding_into_the_wallets_decoder() {
        use prost::Message;
        let msg = tari_rpc::AgcTermResponse {
            tip_height: 2_990,
            tip_epoch: 299,
            term: 0,
            next_boundary: 300,
            epochs_to_boundary: 1,
            has_seal: true,
            seal: Some(tari_rpc::AgcTermSeal {
                revision: 2,
                chunk_count: 3,
                chunks_received: 3,
                complete: true,
                merkle_root: vec![9; 32],
                total: "236732605000000000".into(), // CITY_ACCRUAL_CEILING in base units, a label (Story 1.26; it was 229836200000000000, before 289100000000000000)
                seal_height: 2_700,
            }),
            named_for_removal: vec![tari_rpc::AgcTermRemoval { city: 8, reason_code: 3, reason_text: "idle for a whole term, twice".as_bytes().to_vec() }],
            removed: vec![tari_rpc::AgcRemovedCity { city: 4, removed_epoch: 250 }],
            has_city: true,
            city: Some(tari_rpc::AgcTermCity {
                city: 4,
                annual_rate: "5".into(),
                source: tari_rpc::AgcRateSource::AgcRateGenesis as i32,
                removed: true,
                removed_epoch: 300,
                named_for_removal: false,
            }),
        synced: None,
        tip_age_secs: 0,
        };
        let v = wallet::grpc::decode_term_bytes(Some(4), &msg.encode_to_vec()).expect("the wallet decodes the node's bytes");
        assert_eq!((v.tip_height, v.tip_epoch, v.term, v.next_boundary, v.epochs_to_boundary), (2_990, 299, 0, 300, 1));
        assert!(v.sealed && v.complete);
        assert_eq!(v.named_for_removal.len(), 1);
        assert_eq!((v.named_for_removal[0].city, v.named_for_removal[0].reason_code, v.named_for_removal[0].reason.as_str()), (8, 3, "idle for a whole term, twice"));
        assert_eq!(v.removed, vec![(4, 250)]);
        let c = v.city.unwrap();
        assert_eq!((c.city, c.annual_rate, c.removed_epoch, c.named_for_removal), (4, 5, Some(300), false));
        // The wallet's judgement of that answer: the flag is one epoch ahead of the tip, so it WILL be removed from 300.
        assert!(matches!(wallet::term::notice_for(4, &v), wallet::term::CityNotice::Removed { removed_epoch: 300, in_force: false, .. }));
        // And a named city (not removed) reads as the warning, from the same bytes.
        let mut named = msg.clone();
        named.city = Some(tari_rpc::AgcTermCity { city: 8, annual_rate: "5".into(), source: 0, removed: false, removed_epoch: 0, named_for_removal: true });
        let v = wallet::grpc::decode_term_bytes(Some(8), &named.encode_to_vec()).unwrap();
        assert!(matches!(wallet::term::notice_for(8, &v), wallet::term::CityNotice::NamedForRemoval { epochs_of_notice: 1, reason_code: 3, .. }));
    }

    /// ⭐ **Story 16.9 (DW-522, I-10): the paged counter read is bounded in bytes and in pages.** Page N is served; page N+1 past the last is
    /// `OUT_OF_RANGE` (the driver is asked and refuses before reading a row; a page is never an empty success); a full page of WORST-CASE counters
    /// (every one `u128::MAX`) is under 230 KB, far below the wallet client's 4 MiB decode limit and the server's 8 MiB; past the read bound a
    /// call is refused at once; a node with no model is UNIMPLEMENTED.
    #[test]
    fn story_16_9_a_counters_page_is_bounded_and_a_page_past_the_last_is_refused_without_asking_the_chain() {
        use prost::Message;
        let last = run(city_counters(scripted(|| Ok(())), tari_rpc::AgcCityCountersRequest { page: 2 })).unwrap();
        assert_eq!((last.total_cities, last.page_size, last.page, last.cities.len()), (2_500, 1_000, 2, 500));
        let full = run(city_counters(scripted(|| Ok(())), tari_rpc::AgcCityCountersRequest { page: 0 })).unwrap();
        assert_eq!(full.cities.len(), 1_000);
        let bytes = full.encoded_len();
        println!("story 16.9 worst-case counters page: {bytes} B for 1,000 cities (every counter u128::MAX)");
        assert!(bytes < 230_000, "a worst-case full page is {bytes} bytes");
        assert!(bytes < 4 * 1024 * 1024 / 16 && bytes < tari_common::MAX_GRPC_MESSAGE_SIZE / 16, "far below both limits");
        let e = run(city_counters(scripted(|| Ok(())), tari_rpc::AgcCityCountersRequest { page: 3 })).unwrap_err();
        assert_eq!(e.code(), tonic::Code::OutOfRange, "{e:?}");
        assert_eq!(run(city_counters(None, tari_rpc::AgcCityCountersRequest { page: 0 })).unwrap_err().code(), tonic::Code::Unimplemented);
        static ONE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let _held = ONE.try_acquire().unwrap();
        let e = run(city_counters_bounded(&ONE, 1, scripted(|| Ok(())), tari_rpc::AgcCityCountersRequest { page: 0 })).unwrap_err();
        assert_eq!(e.code(), tonic::Code::ResourceExhausted);
    }

    #[test]
    fn past_the_status_bound_a_status_or_a_counter_is_refused_at_once_and_submit_is_unaffected() {
        static ONE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let _held = ONE.try_acquire().unwrap();
        let e = run(status_bounded(&ONE, 1, Network::LocalNet, scripted(|| Ok(())), tari_rpc::AgcPaymentStatusRequest { nullifier: vec![0; 32], payment: vec![], ..Default::default() })).unwrap_err();
        assert_eq!(e.code(), tonic::Code::ResourceExhausted);
        let e = run(city_counter_bounded(&ONE, 1, scripted(|| Ok(())), tari_rpc::AgcCityCounterRequest { city: 0 })).unwrap_err();
        assert_eq!(e.code(), tonic::Code::ResourceExhausted);
        // Story 18.19: and the city key read.
        let e = run(city_key_bounded(&ONE, 1, scripted(|| Ok(())), tari_rpc::AgcCityKeyRequest { city: 0 })).unwrap_err();
        assert_eq!(e.code(), tonic::Code::ResourceExhausted);
        // Story 8.7c: the Foundation read is bounded the same way.
        let e = run(foundation_bounded(&ONE, 1, scripted(|| Ok(())), tari_rpc::AgcFoundationRequest {})).unwrap_err();
        assert_eq!(e.code(), tonic::Code::ResourceExhausted);
        // Reads draw on their own bound: with the read bound held, a submit still goes through.
        assert!(run(submit(scripted(|| Ok(())), vec![], req(10))).is_ok());
    }
    /// A driver that cannot read the Foundation (or has no genesis yet) answers `Unavailable`; a model error is `Internal`.
    /// A driver that cannot read the Foundation (or has no genesis yet) answers `Unavailable`, never `Internal`.
    #[test]
    fn a_foundation_read_is_unavailable_when_the_driver_cannot_answer_and_internal_on_a_model_error() {
        let e = run(foundation(scripted(|| Ok(())), tari_rpc::AgcFoundationRequest {})).unwrap_err();
        assert_eq!(e.code(), tonic::Code::Unavailable);
        // The request has no argument, so a model error is never the caller's: INTERNAL, not INVALID_ARGUMENT.
        let model: Option<Arc<dyn ChainModelDriver>> = Some(Arc::new(Scripted {
            submit: || Ok(()),
            foundation: || Err(DriverError::Model("the foundation table could not be read".into())),
            block: None,
            rewind_to: None,
            asked: Default::default(),
            items: Default::default(),
            routed: Default::default(),
        }));
        let e = run(foundation(model, tari_rpc::AgcFoundationRequest {})).unwrap_err();
        assert_eq!(e.code(), tonic::Code::Internal);
    }

    #[test]
    fn a_status_answers_with_the_height_the_tip_and_the_safe_depth() {
        let r = run(status(Network::LocalNet, scripted(|| Ok(())), tari_rpc::AgcPaymentStatusRequest { nullifier: vec![0; 32], payment: vec![], ..Default::default() })).unwrap();
        assert_eq!((r.state, r.included_height, r.tip_height, r.safe_depth), (tari_rpc::AgcPaymentState::AgcPaymentIncluded as i32, 7, 9, 720));
        let short = run(status(Network::LocalNet, scripted(|| Ok(())), tari_rpc::AgcPaymentStatusRequest { nullifier: vec![0; 31], payment: vec![], ..Default::default() })).unwrap_err();
        assert_eq!(short.code(), tonic::Code::InvalidArgument);
    }

    /// Story 3.3d (DW-271): the node says WHICH payment spent a nullifier, and says "unknown" rather than guess.
    #[test]
    fn a_status_names_the_payment_that_spent_the_nullifier_and_never_guesses() {
        use tari_rpc::AgcSpentBy::*;
        let mut mine = vec![7u8; 6_920];
        mine[NULLIFIER_AT].copy_from_slice(&[9u8; 32]);
        let mut theirs = mine.clone();
        theirs[100] ^= 1; // the same note (same nullifier), another transaction
        let block = |payments: &[&Vec<u8>]| {
            let mut b = vec![0xAB; 613 + 64 + 4]; // a header, a coinbase and a count, whatever they hold
            for p in payments {
                b.extend_from_slice(p);
            }
            b
        };
        let nf = [9u8; 32];
        assert_eq!(spent_by_of(Some(&block(&[&mine])), &mine, &nf, |_| false), This);
        assert_eq!(spent_by_of(Some(&block(&[&theirs, &mine])), &mine, &nf, |_| false), This, "among others");
        assert_eq!(spent_by_of(Some(&block(&[&theirs])), &mine, &nf, |_| true), Other, "the block spent it with other bytes");
        assert_eq!(spent_by_of(Some(&block(&[&theirs])), &mine, &nf, |_| false), Unknown, "Story 21.20: a block whose body is not its header's never says Other");
        assert_eq!(spent_by_of(None, &mine, &nf, |_| true), Unknown, "a block the node does not hold is not an answer");
        // A kept copy whose body no longer carries the nullifier (damaged on disk: only its header is checked on read) is not
        // evidence that ANOTHER payment won, so it must never become `Other` and a wallet's `Superseded`.
        assert_eq!(spent_by_of(Some(&[]), &mine, &nf, |_| true), Unknown, "an empty block");
        assert_eq!(spent_by_of(Some(&block(&[])), &mine, &nf, |_| true), Unknown, "a block with no payment carrying the nullifier");
        let mut damaged = block(&[&mine]);
        let at = damaged.len() - 6_920 + 40;
        damaged[at] ^= 1;
        assert_eq!(spent_by_of(Some(&damaged), &mine, &nf, |_| true), Unknown, "the nullifier's own bytes damaged");
    }

    /// The handler: nothing asked is NOT_ASKED; a payment that is not about this nullifier, or that is oversize, is refused before any
    /// work; a driver that cannot read the block says UNKNOWN (the scripted driver serves no blocks).
    #[test]
    fn a_status_with_a_payment_is_checked_before_a_block_is_read() {
        let mut p = vec![0u8; 6_920];
        p[NULLIFIER_AT].copy_from_slice(&[0u8; 32]);
        let asked = |nullifier: Vec<u8>, payment: Vec<u8>| tari_rpc::AgcPaymentStatusRequest { nullifier, payment, ..Default::default() };
        let r = run(status(Network::LocalNet, scripted(|| Ok(())), asked(vec![0; 32], vec![]))).unwrap();
        assert_eq!(r.spent_by, tari_rpc::AgcSpentBy::NotAsked as i32);
        let r = run(status(Network::LocalNet, scripted(|| Ok(())), asked(vec![0; 32], p.clone()))).unwrap();
        assert_eq!(r.spent_by, tari_rpc::AgcSpentBy::Unknown as i32, "included at 7, but the scripted driver holds no block");
        let e = run(status(Network::LocalNet, scripted(|| Ok(())), asked(vec![1; 32], p.clone()))).unwrap_err();
        assert_eq!(e.code(), tonic::Code::InvalidArgument, "{e:?}");
        let e = run(status(Network::LocalNet, scripted(|| Ok(())), asked(vec![0; 32], vec![0; 40]))).map(|_| ()).unwrap_err();
        assert_eq!(e.code(), tonic::Code::InvalidArgument, "too short to hold a nullifier: {e:?}");
        let e = run(status(Network::LocalNet, scripted(|| Ok(())), asked(vec![0; 32], vec![0; MAX_PAYMENT_BYTES + 1]))).unwrap_err();
        assert_eq!(e.code(), tonic::Code::InvalidArgument, "{e:?}");
    }

    /// The handler end to end over a driver that serves the block: THIS for the payment it holds, OTHER only when the block is a real
    /// one that spent the note with other bytes (Story 21.20), and UNKNOWN when the nullifier moved between the two reads (a reorg), however the block compares.
    #[test]
    fn a_status_reads_the_kept_block_and_answers_unknown_if_the_nullifier_moved_between_the_reads() {
        let mut mine = vec![7u8; 6_920];
        mine[NULLIFIER_AT].copy_from_slice(&[0u8; 32]);
        let mut theirs = mine.clone();
        theirs[100] ^= 1;
        let mut block = vec![0xAB; 681];
        block.extend_from_slice(&mine);
        let asked = |payment: &Vec<u8>| tari_rpc::AgcPaymentStatusRequest { nullifier: vec![0; 32], payment: payment.clone(), ..Default::default() };
        let spent_by = |driver, payment: &Vec<u8>| run(status(Network::LocalNet, driver, asked(payment))).unwrap().spent_by;
        assert_eq!(spent_by(serving(|| Ok(()), Some(block.clone()), None), &mine), tari_rpc::AgcSpentBy::This as i32);
        // Story 21.20: `Other` is said only of a block whose body is its header's. These bytes are no block at all, so the answer is `Unknown`.
        assert_eq!(spent_by(serving(|| Ok(()), Some(block.clone()), None), &theirs), tari_rpc::AgcSpentBy::Unknown as i32, "a kept copy that is no block");
        // A real block, through the handler's own body check: the genesis block. It holds the asked nullifier's 32 bytes (all zero) and not `theirs`.
        // (`Other` for a real double spend with real proofs is `agc_payment_e2e`'s.)
        let real = tari_core::blocks::genesis_block::get_agc_genesis_block(Network::LocalNet).to_bytes().expect("the genesis encodes");
        assert!(real.windows(32).any(|w| w == [0u8; 32]), "the fixture must carry the nullifier's bytes");
        assert!(body_checks_out(Network::LocalNet, &real), "the fixture must be a block whose body is its header's");
        assert_eq!(spent_by(serving(|| Ok(()), Some(real.clone()), None), &theirs), tari_rpc::AgcSpentBy::Other as i32, "a real block");
        assert_eq!(spent_by(serving(|| Ok(()), Some(real.clone()), Some(8)), &theirs), tari_rpc::AgcSpentBy::Unknown as i32, "a real block, after a reorg");
        let mut damaged = real;
        damaged.push(0);
        assert!(!body_checks_out(Network::LocalNet, &damaged));
        assert_eq!(spent_by(serving(|| Ok(()), Some(damaged), None), &theirs), tari_rpc::AgcSpentBy::Unknown as i32, "a damaged copy of a real block");
        for payment in [&mine, &theirs] {
            assert_eq!(
                spent_by(serving(|| Ok(()), Some(block.clone()), Some(8)), payment),
                tari_rpc::AgcSpentBy::Unknown as i32,
                "the block read may be of another branch: no answer"
            );
        }
    }

    /// ⭐ Story 16.6: the evidence is served ONLY when asked for AND the state is INCLUDED, and never errs the reply: a kept copy that does not decode (or
    /// no kept copy at all) is a reply with no evidence and the same `spent_by` as before. (A decodable block, with real proofs, is `agc_payment_e2e`'s.)
    #[test]
    fn story_16_6_evidence_is_absent_unless_asked_and_a_block_that_does_not_decode_serves_none_without_changing_the_answer() {
        let mut mine = vec![7u8; 6_920];
        mine[NULLIFIER_AT].copy_from_slice(&[0u8; 32]);
        let mut block = vec![0xAB; 681];
        block.extend_from_slice(&mine);
        let ask = |with_evidence: bool, payment: &[u8]| tari_rpc::AgcPaymentStatusRequest { nullifier: vec![0; 32], payment: payment.to_vec(), with_evidence };
        let none = |r: &tari_rpc::AgcPaymentStatusResponse| r.block_hash.is_empty() && r.header.is_empty() && r.payment_ids.is_empty() && r.list_roots.is_empty();
        // Not asked: no evidence, whatever the block.
        let r = run(status(Network::LocalNet, serving(|| Ok(()), Some(block.clone()), None), ask(false, &mine))).unwrap();
        assert!(none(&r) && r.spent_by == tari_rpc::AgcSpentBy::This as i32);
        // Asked, but the kept copy is not a block: no evidence, and `spent_by` is what it was.
        let r = run(status(Network::LocalNet, serving(|| Ok(()), Some(block.clone()), None), ask(true, &mine))).unwrap();
        assert!(none(&r) && r.spent_by == tari_rpc::AgcSpentBy::This as i32 && r.state == tari_rpc::AgcPaymentState::AgcPaymentIncluded as i32, "{r:?}");
        // Asked with no payment named: the block is still not decodable, and `spent_by` stays NOT_ASKED.
        let r = run(status(Network::LocalNet, serving(|| Ok(()), Some(block.clone()), None), ask(true, &[]))).unwrap();
        assert!(none(&r) && r.spent_by == tari_rpc::AgcSpentBy::NotAsked as i32);
        // Asked of a driver that serves no block, or one whose nullifier moved between the reads: no evidence and no error.
        let r = run(status(Network::LocalNet, scripted(|| Ok(())), ask(true, &mine))).unwrap();
        assert!(none(&r) && r.spent_by == tari_rpc::AgcSpentBy::Unknown as i32);
        let r = run(status(Network::LocalNet, serving(|| Ok(()), Some(block), Some(8)), ask(true, &mine))).unwrap();
        assert!(none(&r) && r.spent_by == tari_rpc::AgcSpentBy::Unknown as i32);
        // The named bound itself.
        assert!(MAX_EVIDENCE_BYTES < 4 * 1024 * 1024 && MAX_EVIDENCE_BYTES < tari_common::MAX_GRPC_MESSAGE_SIZE);
    }

    // ---- Story 16.36 (D-823): B7, the gRPC concurrency caps, with the honest control in the same function ---------------------------------------

    /// B7. One client holds EVERY permit of a cap with slow calls; an honest call then is (derived bound): refused at once with the named busy status
    /// (`ResourceExhausted`, a `now_or_never` poll proves it never waited, never queued), and served as soon as ONE permit frees. Control: with nothing
    /// held the honest call is served. A global cap with no per-client share is the accepted limit on a local operator surface (D-803: a remote
    /// listener needs an explicit flag; trigger: the first deployment that serves wallets of many users from one node).
    #[test]
    fn story_16_36_b7_a_held_cap_refuses_the_honest_call_at_once_and_serves_it_when_a_permit_frees() {
        use futures::FutureExt as _;
        static PAYMENTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_CONCURRENT_PAYMENT_CALLS);
        static ITEMS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_CONCURRENT_ITEM_CALLS);
        static STATUS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_CONCURRENT_STATUS_CALLS);
        let status_req = || tari_rpc::AgcPaymentStatusRequest { nullifier: vec![0; 32], payment: vec![], ..Default::default() };
        // Control: nothing held.
        assert!(run(submit_bounded(&PAYMENTS, MAX_CONCURRENT_PAYMENT_CALLS, scripted(|| Ok(())), vec![], req(10))).is_ok());
        assert!(run(submit_item_bounded(&ITEMS, MAX_CONCURRENT_ITEM_CALLS, scripted(|| Ok(())), vec![], item_req(10))).is_ok());
        assert!(run(status_bounded(&STATUS, MAX_CONCURRENT_STATUS_CALLS, Network::LocalNet, scripted(|| Ok(())), status_req())).is_ok());
        // The attacker holds every permit of each cap.
        let mut held_pay: Vec<_> = (0..MAX_CONCURRENT_PAYMENT_CALLS).map(|_| PAYMENTS.try_acquire().unwrap()).collect();
        let mut held_item: Vec<_> = (0..MAX_CONCURRENT_ITEM_CALLS).map(|_| ITEMS.try_acquire().unwrap()).collect();
        let mut held_status: Vec<_> = (0..MAX_CONCURRENT_STATUS_CALLS).map(|_| STATUS.try_acquire().unwrap()).collect();
        let e = submit_bounded(&PAYMENTS, MAX_CONCURRENT_PAYMENT_CALLS, scripted(|| Ok(())), vec![], req(10)).now_or_never().expect("refused at once, never queued").unwrap_err();
        assert_eq!(e.code(), tonic::Code::ResourceExhausted);
        let e = submit_item_bounded(&ITEMS, MAX_CONCURRENT_ITEM_CALLS, scripted(|| Ok(())), vec![], item_req(10)).now_or_never().expect("refused at once").unwrap_err();
        assert_eq!(e.code(), tonic::Code::ResourceExhausted);
        let e = status_bounded(&STATUS, MAX_CONCURRENT_STATUS_CALLS, Network::LocalNet, scripted(|| Ok(())), status_req()).now_or_never().expect("refused at once").unwrap_err();
        assert_eq!(e.code(), tonic::Code::ResourceExhausted);
        // One permit frees: the honest call is served.
        held_pay.pop();
        held_item.pop();
        held_status.pop();
        assert!(run(submit_bounded(&PAYMENTS, MAX_CONCURRENT_PAYMENT_CALLS, scripted(|| Ok(())), vec![], req(10))).is_ok());
        assert!(run(submit_item_bounded(&ITEMS, MAX_CONCURRENT_ITEM_CALLS, scripted(|| Ok(())), vec![], item_req(10))).is_ok());
        assert!(run(status_bounded(&STATUS, MAX_CONCURRENT_STATUS_CALLS, Network::LocalNet, scripted(|| Ok(())), status_req())).is_ok());
        drop((held_pay, held_item, held_status));
    }
}
