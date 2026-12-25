// Copyright 2026. The AggoraCoin Project
//
// Story 2.6h: **what a node says about its AGC chain, over HTTP** (the live test, and any operator's `curl`). The legacy
// `/get_tip_info` read the legacy database and could not answer "what is your tip"; Story 2.6w deleted it. These routes read
// the chain model through its driver handle (`ChainModelHandle`), bytes and hashes only:
//
//   GET /get_agc_tip            -> {"agc": bool, "has_tip": bool, "height": n, "hash": "<64 hex>", "health": "...", "switching": bool}
//   GET /get_agc_hash_at?height=N -> {"height": n, "hash": "<64 hex>"} or 404 above the tip
//
// A legacy node (the slot is empty) answers `{"agc": false}` and 404. Both are read-only: `/get_agc_tip` costs two driver calls
// (`tip`, then `health`, so the two may be read a moment apart), `/get_agc_hash_at` one. I-10 (DW-241's bound, on this door too):
// at most `MAX_CONCURRENT_HTTP_CALLS` of them hold a blocking thread at once; past it a request is refused at once with 429.
//
// Story 25.11: while the model's thread is in a branch command (a switch to another chain), `/get_agc_tip` is answered with the tip and
// health held before it, at once and without a slot; `switching` says blocks are being replaced. Every other route waits as before.
use std::sync::Arc;

use axum::{
    Extension,
    Json,
    extract::Query,
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use tari_core::chain_storage::chain_model_driver::{ChainModelDriver, ChainModelHandle, DrivenTip, DriverError, DriverHealth};

use crate::http::handler::ErrorResponse;

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct AgcTip {
    /// Whether this node runs the AGC note model at all.
    pub agc: bool,
    pub has_tip: bool,
    pub height: u64,
    pub hash: String,
    /// `healthy`, `stuck: <report>`, `poisoned: <why>`, or `unavailable: <why>` (an error asking is never "healthy", DW-228).
    pub health: String,
    /// Story 25.11: the node is replacing its own blocks with another chain's; `height`, `hash` and `health` are those held before.
    #[serde(default)]
    pub switching: bool,
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct AgcHashAt {
    pub height: u64,
    pub hash: String,
}

type Failure = (StatusCode, Json<ErrorResponse>);

/// **I-10:** how many of these requests may wait on the chain model's thread at once. Each holds a `spawn_blocking` thread until the
/// model answers; without a bound, anyone who can reach the HTTP port could pin the blocking pool for nothing.
pub const MAX_CONCURRENT_HTTP_CALLS: usize = 4;

pub(crate) static HTTP_CALLS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_CONCURRENT_HTTP_CALLS);

/// A permit from `bound`, or a 429 at once.
pub(crate) fn permit(bound: &'static tokio::sync::Semaphore) -> Result<tokio::sync::SemaphorePermit<'static>, Failure> {
    bound.try_acquire().map_err(|_| {
        fail(
            StatusCode::TOO_MANY_REQUESTS,
            format!("the node is already serving {MAX_CONCURRENT_HTTP_CALLS} AGC HTTP requests; retry shortly"),
        )
    })
}

fn fail(code: StatusCode, msg: impl Into<String>) -> Failure {
    (code, Json(ErrorResponse::new(msg.into())))
}

/// The tip and health, read from `driver` (blocking: call from `spawn_blocking`).
pub fn read_tip(driver: Option<&dyn ChainModelDriver>) -> Result<AgcTip, String> {
    read_tip_with(driver, crate::critical_tasks::global())
}

/// [`read_tip`] over a given critical-task registry (the seam a test uses; the node passes its one).
pub fn read_tip_with(driver: Option<&dyn ChainModelDriver>, tasks: &crate::critical_tasks::CriticalTasks) -> Result<AgcTip, String> {
    let Some(driver) = driver else {
        return Ok(AgcTip { agc: false, has_tip: false, height: 0, hash: String::new(), health: "no chain model".into(), switching: false });
    };
    let tip = driver.tip().map_err(|e| e.to_string())?;
    let health = driver.health().map_err(|e| e.to_string());
    Ok(tip_answer(tip, health, false, tasks))
}

/// **Story 25.11:** what the node last held, if the model's thread is in a branch command; `None` otherwise. Never blocks. For the
/// HTTP route only: the alert sampler reads [`read_tip`], which waits.
fn read_busy_tip(driver: Option<&dyn ChainModelDriver>, tasks: &crate::critical_tasks::CriticalTasks) -> Option<AgcTip> {
    let busy = driver?.report_tip_while_busy()?;
    Some(tip_answer(busy.tip, Ok(busy.health), busy.switching, tasks))
}

fn tip_answer(
    tip: Option<DrivenTip>,
    health: Result<DriverHealth, String>,
    switching: bool,
    tasks: &crate::critical_tasks::CriticalTasks,
) -> AgcTip {
    let health = match health {
        Ok(DriverHealth::Healthy) => "healthy".to_string(),
        Ok(DriverHealth::Stuck(r)) => format!("stuck: {r}"),
        Ok(DriverHealth::Poisoned(r)) => format!("poisoned: {r}"),
        Err(e) => format!("unavailable: {e}"),
    };
    // Story 18.13: a dead critical task is never `healthy`.
    let health = tasks.annotate(health);
    AgcTip {
        agc: true,
        has_tip: tip.is_some(),
        height: tip.map_or(0, |t| t.height),
        hash: tip.map(|t| hex::encode(t.hash.as_slice())).unwrap_or_default(),
        health,
        switching,
    }
}

/// The hash at `height` (blocking). `Ok(None)` above the tip.
pub fn read_hash_at(driver: &dyn ChainModelDriver, height: u64) -> Result<Option<AgcHashAt>, String> {
    Ok(driver
        .hash_at(height)
        .map_err(|e| e.to_string())?
        .map(|h| AgcHashAt { height, hash: hex::encode(h.as_slice()) }))
}

pub async fn handle_tip(
    Extension(chain_model): Extension<ChainModelHandle>,
) -> Result<Json<AgcTip>, Failure> {
    tip_bounded(&HTTP_CALLS, chain_model.driver()).await
}

async fn tip_bounded(
    calls: &'static tokio::sync::Semaphore,
    driver: Option<Arc<dyn ChainModelDriver>>,
) -> Result<Json<AgcTip>, Failure> {
    // Story 25.11: before the slot, so reads that wait on the model cannot refuse this one.
    if let Some(tip) = read_busy_tip(driver.as_deref(), crate::critical_tasks::global()) {
        return Ok(Json(tip));
    }
    let permit = permit(calls)?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        read_tip(driver.as_deref())
    })
        .await
        .map_err(|e| fail(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map(Json)
        .map_err(|e| fail(StatusCode::INTERNAL_SERVER_ERROR, e))
}

#[derive(Deserialize)]
pub struct HashAtQuery {
    height: u64,
}

pub async fn handle_hash_at(
    Extension(chain_model): Extension<ChainModelHandle>,
    Query(q): Query<HashAtQuery>,
) -> Result<Json<AgcHashAt>, Failure> {
    let driver = chain_model
        .driver()
        .ok_or_else(|| fail(StatusCode::NOT_FOUND, "this node does not run the AGC note model"))?;
    let height = q.height;
    let permit = permit(&HTTP_CALLS)?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        read_hash_at(driver.as_ref(), height)
    })
        .await
        .map_err(|e| fail(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| fail(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .map(Json)
        .ok_or_else(|| fail(StatusCode::NOT_FOUND, format!("no block at height {height}")))
}

/// Story 8.7c: the Foundation's public state, as JSON. Amounts are decimal strings (128-bit), keys and the digest are hex.
/// The digest is a read-only convenience for comparing nodes: NOT a consensus value.
#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct AgcFoundation {
    pub balance: String,
    pub signers: Vec<String>,
    pub threshold: u32,
    pub paid: u64,
    /// Set on every answer: before the genesis the read is refused with 503, never served empty.
    pub cumulative_issuance: String,
    pub has_tip: bool,
    pub tip_height: u64,
    pub digest: String,
}

/// The Foundation state read from `driver` (blocking: call from `spawn_blocking`).
pub fn read_foundation(driver: &dyn ChainModelDriver) -> Result<AgcFoundation, DriverError> {
    let f = driver.foundation_state()?;
    Ok(AgcFoundation {
        balance: f.balance.to_string(),
        signers: f.signers.iter().map(hex::encode).collect(),
        threshold: f.threshold,
        paid: f.paid,
        cumulative_issuance: f.cumulative_issuance.map(|v| v.to_string()).unwrap_or_default(),
        has_tip: f.tip_height.is_some(),
        tip_height: f.tip_height.unwrap_or(0),
        digest: hex::encode(f.digest),
    })
}

pub async fn handle_foundation_read(
    Extension(chain_model): Extension<ChainModelHandle>,
) -> Result<Json<AgcFoundation>, Failure> {
    foundation_bounded(&HTTP_CALLS, chain_model.driver()).await
}

async fn foundation_bounded(
    calls: &'static tokio::sync::Semaphore,
    driver: Option<Arc<dyn ChainModelDriver>>,
) -> Result<Json<AgcFoundation>, Failure> {
    let driver = driver.ok_or_else(|| fail(StatusCode::NOT_FOUND, "this node does not run the AGC note model"))?;
    let permit = permit(calls)?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        read_foundation(driver.as_ref())
    })
        .await
        .map_err(|e| fail(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map(Json)
        .map_err(|e| match e {
            // Pre-genesis (or an engine that does not answer): retry later, not a server fault.
            DriverError::Unavailable(why) => fail(StatusCode::SERVICE_UNAVAILABLE, why),
            e => fail(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        })
}

/// **Story 9.3: the award table as JSON**, for the ten-node agreement check. Counts and a digest; ⛔ no payee and no last link, so a
/// release is not tied to the output it paid (I-7 as amended). The digest is NOT a consensus value.
#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct AgcAwards {
    pub has_tip: bool,
    pub tip_height: u64,
    pub live: u64,
    pub settled: u64,
    pub tombstones: u64,
    pub releases_made: u64,
    pub digest: String,
}

/// The award table read from `driver` (blocking: call from `spawn_blocking`).
pub fn read_awards(driver: &dyn ChainModelDriver) -> Result<AgcAwards, DriverError> {
    let t = driver.award_table()?;
    Ok(AgcAwards {
        has_tip: t.tip_height.is_some(),
        tip_height: t.tip_height.unwrap_or(0),
        live: t.live,
        settled: t.settled,
        tombstones: t.tombstones,
        releases_made: t.releases_made,
        digest: hex::encode(t.digest),
    })
}

pub async fn handle_awards_read(
    Extension(chain_model): Extension<ChainModelHandle>,
) -> Result<Json<AgcAwards>, Failure> {
    let driver = chain_model
        .driver()
        .ok_or_else(|| fail(StatusCode::NOT_FOUND, "this node does not run the AGC note model"))?;
    let permit = permit(&HTTP_CALLS)?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        read_awards(driver.as_ref())
    })
        .await
        .map_err(|e| fail(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map(Json)
        .map_err(|e| match e {
            DriverError::Unavailable(why) => fail(StatusCode::SERVICE_UNAVAILABLE, why),
            e => fail(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        })
}

#[cfg(test)]
pub(crate) mod tests {
    use tari_common::configuration::Network;
    use tari_core::{
        chain_storage::agc_selector::ChainModelHost,
        consensus::BaseNodeConsensusManager,
    };
    use tari_storage::lmdb_store::LMDBConfig;
    use tari_transaction_components::consensus::ConsensusConstantsBuilder;

    use super::*;
    use crate::grpc::agc_blocks::tests::Switching;

    const NET: Network = Network::LocalNet;

    pub(crate) fn host(dir: &std::path::Path, genesis: bool) -> ChainModelHost {
        let rules = BaseNodeConsensusManager::builder(NET)
            .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
            .build()
            .unwrap();
        let host = ChainModelHost::start(NET, rules, dir, LMDBConfig::default(), tari_core::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
        if genesis {
            ChainModelDriver::apply_genesis(&host).unwrap();
        }
        host
    }

    /// Story 25.11: during a switch `/get_agc_tip` answers the tip held before and says so, with no slot free; the read the alert
    /// sampler uses still waits for the model.
    #[test]
    fn story_25_11_the_tip_route_answers_during_a_switch_with_no_free_slot() {
        static NONE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(0);
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let Json(t) = rt.block_on(tip_bounded(&NONE, Some(Arc::new(Switching)))).ok().expect("served");
        assert_eq!((t.height, t.hash, t.switching, t.has_tip), (7, "07".repeat(32), true, true));
        assert_eq!(t.health, "healthy");
        let waited = read_tip(Some(&Switching)).unwrap();
        assert_eq!((waited.height, waited.switching), (9, false));
    }

    /// Story 18.13: a dead critical task on the registry `read_tip` annotates makes the health read `unavailable: critical task ...`, not `healthy`.
    #[test]
    fn a_dead_critical_task_makes_read_tip_report_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let h = host(dir.path(), true);
        let tasks = crate::critical_tasks::CriticalTasks::new();
        assert_eq!(read_tip_with(Some(&h), &tasks).unwrap().health, "healthy");
        tasks.mark_dead(crate::critical_tasks::PEER_SYNC, "ended");
        let t = read_tip_with(Some(&h), &tasks).unwrap();
        assert!(t.health.starts_with("unavailable: critical task") && t.health.contains("peer_sync"), "{}", t.health);
    }

    #[test]
    fn a_legacy_node_says_it_is_not_agc() {
        let t = read_tip(None).unwrap();
        assert!(!t.agc && !t.has_tip);
    }

    #[test]
    fn an_agc_node_reports_its_tip_health_and_hashes() {
        let dir = tempfile::tempdir().unwrap();
        let h = host(dir.path(), false);
        let before = read_tip(Some(&h)).unwrap();
        assert!(before.agc && !before.has_tip, "an engine with no genesis has no tip: {before:?}");
        ChainModelDriver::apply_genesis(&h).unwrap();
        let t = read_tip(Some(&h)).unwrap();
        assert!(t.agc && t.has_tip && t.height == 0 && t.health == "healthy" && t.hash.len() == 64, "{t:?}");
        let at0 = read_hash_at(&h, 0).unwrap().expect("genesis hash");
        assert_eq!(at0.hash, t.hash);
        assert_eq!(read_hash_at(&h, 1).unwrap(), None, "above the tip there is nothing");
    }

    /// I-10: past the bound a request is refused at once with 429, and a permit comes back when a request ends. (A local semaphore of
    /// the same shape, so the test cannot race the handlers' process-wide one.)
    #[test]
    fn past_the_bound_a_request_is_refused_at_once() {
        static BOUND: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_CONCURRENT_HTTP_CALLS);
        let held: Vec<_> = (0..MAX_CONCURRENT_HTTP_CALLS).map(|_| permit(&BOUND).unwrap_or_else(|_| panic!("within the bound"))).collect();
        let (code, _) = permit(&BOUND).expect_err("past the bound");
        assert_eq!(code, StatusCode::TOO_MANY_REQUESTS);
        drop(held);
        assert!(permit(&BOUND).is_ok(), "a permit comes back when a request ends");
    }

    /// Story 8.7c: the Foundation read is refused with 429 past the bound, and answers 404 on a legacy node.
    #[test]
    fn the_foundation_read_is_bounded_and_absent_on_a_legacy_node() {
        static ONE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let dir0 = tempfile::tempdir().unwrap();
        let fresh: Arc<dyn ChainModelDriver> = Arc::new(host(dir0.path(), false));
        let (code, _) = rt.block_on(foundation_bounded(&ONE, Some(fresh))).err().expect("pre-genesis");
        assert_eq!(code, StatusCode::SERVICE_UNAVAILABLE, "no genesis yet is retryable, not a 500");
        let dir = tempfile::tempdir().unwrap();
        let driver: Arc<dyn ChainModelDriver> = Arc::new(host(dir.path(), true));
        let held = ONE.try_acquire().unwrap();
        let (code, _) = rt.block_on(foundation_bounded(&ONE, Some(driver.clone()))).err().expect("refused");
        assert_eq!(code, StatusCode::TOO_MANY_REQUESTS);
        drop(held);
        let Json(f) = rt.block_on(foundation_bounded(&ONE, Some(driver.clone()))).ok().expect("served");
        assert_eq!((f.threshold, f.paid, f.digest.len()), (1, 0, 64));
        assert!(f.balance.parse::<u128>().unwrap() > 0);
        assert!(f.has_tip && f.tip_height == 0, "genesis is the tip");
        // The wrapper serves the driver's read field for field (the values themselves, the mint included, are pinned against
        // phase1-math at the driver: tari_core's story_8_7c.rs; no mechanism constant is restated here, mechanisms.md section 2).
        let d = driver.foundation_state().expect("the driver's own read");
        assert_eq!(f.balance, d.balance.to_string());
        assert_eq!(f.signers, d.signers.iter().map(hex::encode).collect::<Vec<_>>());
        assert_eq!(f.cumulative_issuance, d.cumulative_issuance.expect("set after the genesis").to_string());
        assert_eq!(f.digest, hex::encode(d.digest));
        // The JSON keys are exactly what testnet/scripts/agc_live.py reads.
        let keys: std::collections::BTreeSet<String> =
            serde_json::to_value(&f).unwrap().as_object().unwrap().keys().cloned().collect();
        let want: std::collections::BTreeSet<String> =
            ["balance", "signers", "threshold", "paid", "cumulative_issuance", "has_tip", "tip_height", "digest"].map(String::from).into();
        assert_eq!(keys, want);
        let (code, _) = rt.block_on(foundation_bounded(&ONE, None)).err().expect("legacy");
        assert_eq!(code, StatusCode::NOT_FOUND);
    }

    /// Story 9.3: the award-table read is unavailable (503) before the genesis (the 404 with no driver is `server.rs`'s); after it, it serves the driver's own
    /// read, field for field, under exactly the JSON keys the live scripts read. It carries no payee and no link.
    #[test]
    fn the_award_read_is_unavailable_before_genesis_and_serves_the_drivers_read_after() {
        let dir0 = tempfile::tempdir().unwrap();
        let fresh = host(dir0.path(), false);
        assert!(matches!(read_awards(&fresh), Err(DriverError::Unavailable(_))), "no genesis, nothing to report");
        let dir = tempfile::tempdir().unwrap();
        let h = host(dir.path(), true);
        let a = read_awards(&h).unwrap();
        let d = h.award_table().unwrap();
        assert_eq!((a.live, a.settled, a.tombstones, a.releases_made, a.tip_height), (0, 0, 0, 0, 0));
        assert!(a.has_tip);
        assert_eq!(a.digest, hex::encode(d.digest));
        assert_eq!(a.digest.len(), 64);
        let keys: std::collections::BTreeSet<String> =
            serde_json::to_value(&a).unwrap().as_object().unwrap().keys().cloned().collect();
        let want: std::collections::BTreeSet<String> =
            ["has_tip", "tip_height", "live", "settled", "tombstones", "releases_made", "digest"].map(String::from).into();
        assert_eq!(keys, want, "no payee, no last link, no output");
    }
}
