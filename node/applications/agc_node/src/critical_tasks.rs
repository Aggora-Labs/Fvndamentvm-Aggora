// Copyright 2026. The AggoraCoin Project
//
// ⭐ **Story 18.13 item 3 (D-828, D-827 R12): a node whose critical task has died never reports healthy.**
//
// A task that dies by panic, or ends early, used to leave the node looking fine: the peer sync gone means a stale tip and no word, the alert sampler gone means no
// alert ever fires again. This module is the ONE list of the critical tasks ([`CRITICAL_TASKS`]), a registry of those that have died, and [`supervise`], which every
// spawn site of a critical task goes through. The health read (`/get_agc_tip`, which the alert sampler also reads) passes its text through [`CriticalTasks::annotate`]:
// a `healthy` text becomes `unavailable: critical task <name> ended ...`. A `stuck:` or `poisoned:` text is left as it is (it is the more specific cause).
//
// Which tasks are critical, and why (the rest are not):
// - `readiness_grpc`: the start-up readiness server; critical only until READY (it is shut down on purpose then), so its end is judged against its own shutdown.
// - `alert_sampler`: without it no alert ever fires again and the alerts route serves a stale read.
// - `block_relay`: without it new blocks are no longer pushed to peers (the poll still runs, so it is degraded, not blind; still a task whose silent loss is a fault).
// - `peer_sync`: without it blocks no longer arrive from peers: a stale tip with nothing said.
// - `tx_relay`: without it admitted payments and items are no longer forwarded.
// - `chain_model_host`: the chain-model thread; a death ends the process (Story 12.17), and this marks the health read first.
// - `merge_mining_rpc` (Story 19.14): the merge-mining port P2Pool polls, when the operator configured it; without it the pool silently stops mining AGC.
// NOT critical: the per-peer and per-send tasks (bounded, short, and a loss is one peer or one item), the ban sink, the metrics task, the gRPC health updater
// (it only mirrors status), and the one-shot blocking reads. Each is replaced by the next poll or has a consumer that notices.
//
// ⛔ Report-only: nothing reads this back into a verdict, a ban, a score or an ordering.
use std::{
    collections::BTreeMap,
    sync::{Mutex, OnceLock},
};

use log::*;

const LOG_TARGET: &str = "agc::critical_tasks";

pub const READINESS_GRPC: &str = "readiness_grpc";
pub const ALERT_SAMPLER: &str = "alert_sampler";
pub const BLOCK_RELAY: &str = "block_relay";
pub const PEER_SYNC: &str = "peer_sync";
pub const TX_RELAY: &str = "tx_relay";
pub const CHAIN_MODEL_HOST: &str = "chain_model_host";
/// Story 19.14: the merge-mining JSON-RPC port (only on a node whose operator set `merge_mining_rpc_listen_address`).
pub const MERGE_MINING_RPC: &str = "merge_mining_rpc";

/// The critical tasks, named in one place. Every spawn site passes one of these names to [`supervise`] (a test greps for it).
pub const CRITICAL_TASKS: [&str; 7] = [READINESS_GRPC, ALERT_SAMPLER, BLOCK_RELAY, PEER_SYNC, TX_RELAY, CHAIN_MODEL_HOST, MERGE_MINING_RPC];

/// The critical tasks that have ended when they should not have, with why.
#[derive(Debug, Default)]
pub struct CriticalTasks {
    dead: Mutex<BTreeMap<&'static str, String>>,
}

impl CriticalTasks {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records that `name` ended. A name that is not in [`CRITICAL_TASKS`] is ignored (a programming slip must not invent a fault). The first reason wins.
    pub fn mark_dead(&self, name: &str, why: impl Into<String>) {
        if let Some(known) = CRITICAL_TASKS.iter().find(|t| **t == name) {
            self.dead.lock().unwrap_or_else(|e| e.into_inner()).entry(known).or_insert_with(|| why.into());
        }
    }

    /// The first dead task (in list order), as `name: why`.
    pub fn first_dead(&self) -> Option<String> {
        let dead = self.dead.lock().unwrap_or_else(|e| e.into_inner());
        CRITICAL_TASKS.iter().find_map(|t| dead.get(t).map(|why| format!("{t}: {why}")))
    }

    /// The health text with the dead tasks taken into account: a `healthy` read with a dead critical task is `unavailable: ...`; every other text is unchanged.
    pub fn annotate(&self, health_text: String) -> String {
        match (health_text.as_str(), self.first_dead()) {
            ("healthy", Some(dead)) => format!("unavailable: critical task {dead}"),
            _ => health_text,
        }
    }
}

/// The node's one registry.
pub fn global() -> &'static CriticalTasks {
    static GLOBAL: OnceLock<CriticalTasks> = OnceLock::new();
    GLOBAL.get_or_init(CriticalTasks::new)
}

/// Watches a critical task's handle on `registry`: when it ends (by return, panic or cancel) and `expected_end()` is false, the task is marked dead and an
/// `error` line says so. `expected_end` is how a task that ends on purpose (a shutdown) is not a fault.
pub fn supervise_on<T: Send + 'static>(
    registry: &'static CriticalTasks,
    name: &'static str,
    handle: tokio::task::JoinHandle<T>,
    expected_end: impl Fn() -> bool + Send + 'static,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let why = match handle.await {
            Ok(_) => "ended".to_string(),
            Err(e) if e.is_panic() => format!("panicked: {e}"),
            Err(e) => format!("was cancelled: {e}"),
        };
        if expected_end() {
            return;
        }
        error!(target: LOG_TARGET, "the critical task `{name}` {why}: the node no longer reports healthy until it is restarted");
        registry.mark_dead(name, why);
    })
}

/// [`supervise_on`] the node's one registry.
pub fn supervise<T: Send + 'static>(
    name: &'static str,
    handle: tokio::task::JoinHandle<T>,
    expected_end: impl Fn() -> bool + Send + 'static,
) -> tokio::task::JoinHandle<()> {
    supervise_on(global(), name, handle, expected_end)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// Kills (panics) or finishes early the task `name`, supervises it on a fresh registry and waits for the verdict.
    async fn kill(name: &'static str, panic: bool) -> &'static CriticalTasks {
        let registry: &'static CriticalTasks = Box::leak(Box::new(CriticalTasks::new()));
        let task = tokio::spawn(async move {
            if panic {
                panic!("killed by the test");
            }
        });
        supervise_on(registry, name, task, || false).await.unwrap();
        registry
    }

    async fn assert_reported(name: &'static str) {
        for panic in [true, false] {
            let r = kill(name, panic).await;
            let text = r.annotate("healthy".to_string());
            assert_ne!(text, "healthy", "{name} dead (panic={panic}) must not read healthy");
            assert!(text.starts_with("unavailable: ") && text.contains(name), "{text}");
        }
    }

    #[test]
    fn a_live_node_reads_healthy_and_a_more_specific_cause_is_kept() {
        let r = CriticalTasks::new();
        assert_eq!(r.annotate("healthy".into()), "healthy");
        r.mark_dead(PEER_SYNC, "ended");
        assert_eq!(r.annotate("stuck: x".into()), "stuck: x");
        assert_eq!(r.annotate("poisoned: x".into()), "poisoned: x");
        r.mark_dead("not_a_task", "x");
        assert_eq!(r.first_dead().as_deref(), Some("peer_sync: ended"));
    }

    #[tokio::test]
    async fn an_expected_end_is_not_a_fault() {
        let registry: &'static CriticalTasks = Box::leak(Box::new(CriticalTasks::new()));
        let task = tokio::spawn(async {});
        supervise_on(registry, READINESS_GRPC, task, || true).await.unwrap();
        assert_eq!(registry.annotate("healthy".into()), "healthy");
        tokio::time::sleep(Duration::from_millis(1)).await;
    }

    #[tokio::test]
    async fn a_dead_critical_task_makes_the_node_report_unhealthy_readiness_grpc() {
        assert_reported(READINESS_GRPC).await;
    }

    #[tokio::test]
    async fn a_dead_critical_task_makes_the_node_report_unhealthy_alert_sampler() {
        assert_reported(ALERT_SAMPLER).await;
    }

    #[tokio::test]
    async fn a_dead_critical_task_makes_the_node_report_unhealthy_block_relay() {
        assert_reported(BLOCK_RELAY).await;
    }

    #[tokio::test]
    async fn a_dead_critical_task_makes_the_node_report_unhealthy_peer_sync() {
        assert_reported(PEER_SYNC).await;
    }

    #[tokio::test]
    async fn a_dead_critical_task_makes_the_node_report_unhealthy_tx_relay() {
        assert_reported(TX_RELAY).await;
    }

    #[tokio::test]
    async fn a_dead_critical_task_makes_the_node_report_unhealthy_chain_model_host() {
        assert_reported(CHAIN_MODEL_HOST).await;
    }

    #[tokio::test]
    async fn story_19_14_a_dead_critical_task_makes_the_node_report_unhealthy_merge_mining_rpc() {
        assert_reported(MERGE_MINING_RPC).await;
    }

    /// Every named task is supervised at a spawn site, and each is passed to `supervise` by its constant (a task added to the list and not wired fails here).
    #[test]
    fn every_critical_task_is_supervised_at_its_spawn_site() {
        let lib = include_str!("lib.rs");
        for constant in ["ALERT_SAMPLER", "BLOCK_RELAY", "PEER_SYNC", "TX_RELAY", "MERGE_MINING_RPC"] {
            assert!(lib.contains(&format!("critical_tasks::supervise(critical_tasks::{constant}")), "{constant} has no supervise call in lib.rs");
        }
        assert!(lib.contains("critical_tasks::global().mark_dead(critical_tasks::READINESS_GRPC"), "the readiness server's early end is not recorded");
        assert!(lib.contains("critical_tasks::global().mark_dead(critical_tasks::CHAIN_MODEL_HOST"), "the chain-model host's death is not recorded");
    }
}
