// Copyright 2026. The AggoraCoin Project
//
// Story 2.6d, DW-165 / DW-167 (D-81 §7): **the operator's command to repair the AGC chain state, and the node's start-up check
// that it is not poisoned.**
//
// Story 2.6c built `AgcChainState::repair_rewind` as a library function and nothing in `agc_node` could reach it. This is that
// binding. The shape is D-63 §3's: ONE command, to a NAMED height, never cleared by the thing that set it, recording why, loud.
//
//   agc_node --repair-agc-state <HEIGHT>                         the DRY RUN: prints every block that would be discarded
//   agc_node --repair-agc-state <HEIGHT> --confirm-repair <HEIGHT>   does it, and only if the two numbers are the same
//
// A mistyped height discards the wrong blocks irreversibly (DW-167), which is why the default is the dry run and why the second
// number must be typed again. The command works on the store at `<data_dir>/agc_state` and runs while the node is stopped.
//
// ⛔ **Nothing in `agc_node` opens an `AgcChainState` on a live path yet** (the live node is still Tari's chain until the
// cutover's live wiring lands); this module reads and repairs the store a poisoned `AgcChainState` leaves behind. The start-up
// check below reads the poison **sidecar** without opening the store (DW-166), which is also what makes it work when the store
// itself is the thing that is broken.
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use log::*;
use minotari_app_grpc::tari_rpc::readiness_status::State as ReadinessState;
use tari_common::{
    configuration::Network,
    exit_codes::{ExitCode, ExitError},
};
use tari_core::{
    chain_storage::{
        agc_selector::ChainModelError,
        agc_state::{
            operator::{self, RepairCommandError},
            sidecar::poison_note_in,
            AgcStateError,
            StateHealth,
        },
        chain_model_driver::{ChainModelHandle, ChainModelStatus},
    },
};
use tari_storage::lmdb_store::LMDBConfig;

use crate::{grpc::readiness_grpc_server::ReadinessStatusHandler, BaseNodeConfig};

const LOG_TARGET: &str = "minotari::base_node::app";

/// The directory of the AGC chain state's store: beside the legacy `db`, never inside it. Delegates to the adapter's
/// function (Story 2.6e), so the node and this repair command can never disagree about where the store is.
/// Story 16.20: the verifier-fault counter the alert classifier samples (`alerts.rs`), read through this already-exempt file so
/// `alerts.rs` names no service path (`agc_service_is_reachable_from_no_live_path`). A read of one atomic; no service call.
pub fn verifier_fault_count() -> u64 {
    tari_core::agc_service::mempool::verifier_fault_count()
}

/// Story 28.9: said at most this often while peers of another genesis keep being seen.
const OTHER_GENESIS_NOTICE_EVERY: Duration = Duration::from_secs(3600);

/// **Story 28.9:** the console notice for a sync peer whose chain starts from another genesis (the sync itself only writes a log file). The alert sampler
/// asks it at each tick.
#[derive(Default)]
pub struct OtherGenesisNotice {
    seen: u64,
    said: Option<Instant>,
}

impl OtherGenesisNotice {
    /// What to say now, given `count` (`agc_sync::other_genesis_count`): only for something new, and not again within the hour.
    pub fn due(&mut self, count: u64, now: Instant) -> Option<&'static str> {
        let new = count > self.seen;
        self.seen = count;
        if !new || self.said.is_some_and(|at| now.saturating_duration_since(at) < OTHER_GENESIS_NOTICE_EVERY) {
            return None;
        }
        self.said = Some(now);
        Some(
            "A peer starts its chain from another genesis than this node, so one of the two is out of date. If a test network was reset, stop this node, \
update it (`git pull && make node`) and start it: it then names the one command that sets the old chain aside. If this node is already up to date, the peer \
is the old one and there is nothing to do here (a single peer can also say this falsely).",
        )
    }
}

pub fn agc_state_dir(config: &BaseNodeConfig) -> PathBuf {
    tari_core::chain_storage::agc_selector::agc_state_dir_in(&config.data_dir)
}

/// **Story 28.9: what an operator is told when the chain model does not open because the data directory was made under another genesis** (a test network that
/// was reset) or in another store format, and the one command that starts again. It moves the whole `data_dir` aside and deletes nothing; the identity and the
/// settings are in `config/`, not there. The node itself moves nothing.
pub struct StartAgain {
    /// Why the node did not start.
    pub why: String,
    /// The one command to run, on a stopped node.
    pub command: String,
}

/// `None` for every other failure to open: moving the directory aside is not its cure.
pub fn start_again(data_dir: &Path, error: &ChainModelError) -> Option<StartAgain> {
    let (why, suffix) = match error {
        ChainModelError::State(AgcStateError::GenesisMismatch { network, expected, found }) => {
            let looks = if *network == Network::MainNet { "" } else { " This is what a test network reset looks like." };
            (
                format!(
                    "Its data directory holds a chain that starts from another genesis ({found}) than this program's {network:?} chain ({expected}).{looks} \
The old chain and its coins are not the chain this program follows. If you meant another network or another directory, check --network and --base-path instead."
                ),
                format!("genesis-{}", found.get(..8).unwrap_or(found)),
            )
        },
        ChainModelError::State(AgcStateError::FormatMismatch { found, expected }) => {
            let found = found.map_or_else(|| "none".to_string(), |v| v.to_string());
            (
                format!("Its data directory was written by another version of the node (store format {found}, this program writes {expected})."),
                format!("format-{found}"),
            )
        },
        _ => return None,
    };
    // Absolute, so that the command works from any directory. A symbolic link is not followed: the command moves the link, and the node makes a new directory.
    let dir = std::path::absolute(data_dir).unwrap_or_else(|_| data_dir.to_path_buf()).display().to_string();
    let dir = dir.trim_end_matches('/');
    let quoted = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
    Some(StartAgain { why, command: format!("mv -- {} {}", quoted(dir), quoted(&format!("{dir}.{suffix}"))) })
}

/// The start-up check (DW-165): `Err(reason)` if the AGC chain state in `dir` is poisoned and has not been repaired. Reads the
/// sidecar only; opens nothing. A directory that does not exist is not poisoned.
pub fn check_not_poisoned(dir: &Path) -> Result<(), String> {
    match poison_note_in(dir) {
        Ok(None) => Ok(()),
        Ok(Some(note)) => Err(note.describe()),
        Err(e) => Err(format!("the poison sidecar in {} could not be read ({e}); treating the state as poisoned", dir.display())),
    }
}

/// **Story 2.6i (DW-165's remainder): what the readiness status says for an engine's health.** `None` for a healthy engine
/// (readiness is whatever else it is). Poisoned and stuck are different conditions with different remedies, so they are
/// different values.
pub fn readiness_for(health: &StateHealth) -> Option<ReadinessState> {
    match health {
        StateHealth::Healthy => None,
        StateHealth::Stuck(_) => Some(ReadinessState::ChainStateStuck),
        StateHealth::Poisoned(_) => Some(ReadinessState::ChainStatePoisoned),
    }
}

/// **Story 2.6f (DW-230, decision (c)): what the readiness status says for the live chain model's status.**
///
/// ⭐ **WHO SENDS `CHAIN_STATE_STUCK = 91`: the node's start-up, in `run_base_node_with_cli`, immediately before it would send READY.**
/// ⭐ **IS READY -> 91 A LEGAL TRANSITION: NO.** Readiness is a START-UP state machine, and its gRPC server is shut down the moment
/// READY is sent (`readiness_grpc_shutdown.trigger()`), so there is no listener to receive a transition after READY. A node that
/// becomes stuck AFTER it is ready is reported by `ChainModelHandle::status()` (and an error-level log from the
/// caller that polls it), which Story 2.6g puts on the main gRPC status. An engine that does not ANSWER is mapped like a poisoned
/// one (it validates nothing), never to healthy (DW-228).
pub fn readiness_for_status(status: &ChainModelStatus) -> Option<ReadinessState> {
    match status {
        ChainModelStatus::NoChainModel | ChainModelStatus::Healthy => None,
        ChainModelStatus::Stuck(_) => Some(ReadinessState::ChainStateStuck),
        ChainModelStatus::Poisoned(_) | ChainModelStatus::Unavailable(_) => Some(ReadinessState::ChainStatePoisoned),
    }
}

/// **The start-up decision, as a pure function (Story 2.6f).** Given the live chain model's status, what readiness state to send
/// INSTEAD of READY (`None`: send READY), and whether start-up must stop. A stuck model still follows its own chain and says so, so
/// start-up continues; a poisoned or silent one validates nothing, so start-up ends with `DbInconsistentState`.
pub fn startup_gate(status: &ChainModelStatus) -> (Option<ReadinessState>, Result<(), ExitError>) {
    let state = readiness_for_status(status);
    let verdict = match status {
        ChainModelStatus::Poisoned(_) | ChainModelStatus::Unavailable(_) => Err(ExitError::new(
            ExitCode::DbInconsistentState,
            format!("the AGC chain model is not healthy at start-up: {status:?}"),
        )),
        _ => Ok(()),
    };
    (state, verdict)
}

/// **Story 2.17 (DW-330): how long the start-up gate waits out a BUSY Health.** The HTTP server is already listening when the gate
/// runs (`bootstrap.rs`), so a client polling `get_agc_tip` can hold the engine's one Health slot. "Busy" (the engine thread is
/// alive, another caller's Health is in flight) is not "unavailable"; the gate asks again every [`STARTUP_BUSY_PAUSE`], at most
/// [`STARTUP_BUSY_ATTEMPTS`] times: 50 x 200 ms = at most 49 pauses (9.8 s), about twice `HEALTH_TIMEOUT` (5 s); a busy answer returns at once, so the attempts add no wait of their own. A dead thread, a silence past
/// `health_timeout` and a poisoned engine are NOT waited on. ⛔ If the bound runs out the answer is `Unavailable`, never Healthy.
pub(crate) const STARTUP_BUSY_ATTEMPTS: u32 = 50;
pub(crate) const STARTUP_BUSY_PAUSE: std::time::Duration = std::time::Duration::from_millis(200);

/// The start-up's read of the live chain model, waiting out "busy" (Story 2.17). Each read blocks (a bounded wait on the model's
/// thread), so it runs off the async executor; if THAT task fails the answer is "unavailable", never "healthy".
async fn read_startup_status(chain_model: ChainModelHandle, attempts: u32, pause: std::time::Duration) -> ChainModelStatus {
    let attempts = attempts.max(1);
    let mut last_busy = String::new();
    for attempt in 0..attempts {
        if attempt > 0 {
            tokio::time::sleep(pause).await;
        }
        let handle = chain_model.clone();
        match tokio::task::spawn_blocking(move || handle.try_status()).await {
            Ok(Ok(status)) => {
                if attempt > 0 {
                    info!(target: LOG_TARGET, "The AGC chain model was busy at start-up; it answered on attempt {} of {attempts}", attempt + 1);
                }
                return status;
            },
            Ok(Err(busy)) => last_busy = busy,
            Err(e) => return ChainModelStatus::Unavailable(e.to_string()),
        }
    }
    ChainModelStatus::Unavailable(format!("still busy after {attempts} attempts {pause:?} apart: {last_busy}"))
}

/// **The start-up's read of the live chain model, sent to the readiness status (Story 2.6f, DW-230 decision (c)).** READY for
/// no model or a healthy one; otherwise the state [`startup_gate`] names, INSTEAD of READY. `Err` means start-up must stop.
/// The read is [`read_startup_status`]: one answer of the gate's own, asking again only while another caller's Health makes the
/// engine BUSY (Story 2.17), and "unavailable", never "healthy", if that runs out or the blocking task fails. With the flag false
/// (every network) the slot is empty and this sends READY.
pub(crate) async fn send_startup_chain_model_status(
    chain_model: ChainModelHandle,
    readiness: &ReadinessStatusHandler,
) -> Result<(), ExitError> {
    let status = read_startup_status(chain_model, STARTUP_BUSY_ATTEMPTS, STARTUP_BUSY_PAUSE).await;
    let (state, verdict) = startup_gate(&status);
    match state {
        None => readiness.send_readiness_status(ReadinessState::Ready),
        Some(state) => {
            error!(target: LOG_TARGET, "The AGC chain model is not healthy at start-up: {status:?}");
            readiness.send_readiness_status(state);
        },
    }
    verdict
}

/// The error a node returns when it finds the state poisoned: it will not start, and it says what to run.
pub fn poisoned_exit(dir: &Path, reason: &str) -> ExitError {
    ExitError::new(
        ExitCode::DbInconsistentState,
        format!(
            "THE AGC CHAIN STATE IN {} IS POISONED AND HAS NOT BEEN REPAIRED: {reason}. This node will not start over it. Stop \
             the node and run `agc_node --repair-agc-state <HEIGHT>` to see exactly what rewinding to a height would discard, \
             then add `--confirm-repair <HEIGHT>` (the same number) to do it. A founder checkpoint cannot repair it (D-42).",
            dir.display()
        ),
    )
}

/// Renders a plan for a human (the engine-side function, re-exported: Story 2.6p moved the flow beside the engine so it is testable).
pub use operator::render_plan;

#[cfg(test)]
fn open_store(dir: &Path, config: LMDBConfig) -> Result<Box<tari_core::chain_storage::atomic::LmdbAtomicStore>, ExitError> {
    operator::open_store(dir, config).map_err(to_exit)
}

fn to_exit(e: RepairCommandError) -> ExitError {
    let code = match &e {
        RepairCommandError::Config(_) => ExitCode::ConfigError,
        RepairCommandError::Input(_) => ExitCode::InputError,
        RepairCommandError::Database(_) => ExitCode::DatabaseError,
    };
    ExitError::new(code, e.to_string())
}

/// `agc_node --repair-agc-state <height> [--confirm-repair <height>]`. Returns the text to print. The flow itself is
/// [`operator::run_repair`] (Story 2.6p: the resync gate, the stuck text and the kept-block trim live there, with its tests).
pub fn run_repair_command(
    network: Network,
    dir: &Path,
    height: u64,
    confirm: Option<u64>,
    config: LMDBConfig,
) -> Result<String, ExitError> {
    operator::run_repair(network, dir, height, confirm, config, &|| tari_core::validation::payment::PaymentValidator::new().map_err(|r| format!("{r:?}")))
        .map_err(to_exit)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use minotari_app_grpc::tari_rpc::readiness_status::Status as ReadinessStatusEnum;
    use tari_core::{
        chain_storage::{
            agc_state::sidecar::PoisonSidecar,
            chain_model_driver::{
                ChainModelDriver,
                DriverError,
                DriverHealth,
                DrivenBlock,
                DrivenForkChoice,
                DrivenReorg,
                DrivenTemplate,
                DrivenTip,
            },
        },
    };

    use tari_core::chain_storage::atomic::LmdbAtomicStore;

    use super::*;
    use crate::grpc::readiness_grpc_server::ReadinessGrpcServer;

    /// A driver whose only answer is its health; every other verb is never called by the start-up.
    struct HealthOnly(Result<DriverHealth, String>);

    impl ChainModelDriver for HealthOnly {
        fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
            unreachable!("start-up reads health only")
        }

        fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
            unreachable!("start-up reads health only")
        }

        fn apply_block_bytes(&self, _: Vec<u8>) -> Result<DrivenBlock, DriverError> {
            unreachable!("start-up reads health only")
        }

        fn choose_fork_bytes(&self, _: u64, _: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
            unreachable!("start-up reads health only")
        }

        fn reorg_or_restore_bytes(&self, _: u64, _: Vec<Vec<u8>>, _: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
            unreachable!("start-up reads health only")
        }

        fn build_template(&self, _: Vec<u8>, _: usize) -> Result<tari_core::chain_storage::chain_model_driver::DrivenTemplate, DriverError> {
            unreachable!("start-up reads health only")
        }

        fn health(&self) -> Result<DriverHealth, DriverError> {
            self.0.clone().map_err(DriverError::Unavailable)
        }
    }

    /// A driver with a tip and a scripted health, for the DW-299 trigger, which reads `tip` and `health` and nothing else. Here and
    /// not in `cutover.rs` because Story 2.6c's reachability scan allows the trait's verbs to be named in this file and no wider (the
    /// `SlotFiller` precedent, Story 2.11: no allowlist is widened).
    struct TipAndHealth(Result<DriverHealth, String>);

    impl ChainModelDriver for TipAndHealth {
        fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
            Ok(Some(DrivenTip { height: 5, hash: Default::default() }))
        }

        fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
            unreachable!("the trigger reads tip and health only")
        }

        fn apply_block_bytes(&self, _: Vec<u8>) -> Result<DrivenBlock, DriverError> {
            unreachable!("the trigger reads tip and health only")
        }

        fn choose_fork_bytes(&self, _: u64, _: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
            unreachable!("the trigger reads tip and health only")
        }

        fn reorg_or_restore_bytes(&self, _: u64, _: Vec<Vec<u8>>, _: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
            unreachable!("the trigger reads tip and health only")
        }

        fn build_template(&self, _: Vec<u8>, _: usize) -> Result<DrivenTemplate, DriverError> {
            unreachable!("the trigger reads tip and health only")
        }

        fn health(&self) -> Result<DriverHealth, DriverError> {
            self.0.clone().map_err(DriverError::Unavailable)
        }
    }

    /// Story 2.17 (DW-330): a driver that answers "busy" (another caller's Health in flight) `busy_first` times, then `then`, counting
    /// every ask.
    struct BusyThen {
        busy_first: u32,
        then: Result<DriverHealth, String>,
        asks: std::sync::atomic::AtomicU32,
    }

    impl BusyThen {
        fn handle(busy_first: u32, then: Result<DriverHealth, String>) -> (ChainModelHandle, Arc<BusyThen>) {
            let driver = Arc::new(BusyThen { busy_first, then, asks: Default::default() });
            let handle = ChainModelHandle::default();
            handle.set(driver.clone());
            (handle, driver)
        }
    }

    impl ChainModelDriver for BusyThen {
        fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
            unreachable!("start-up reads health only")
        }

        fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
            unreachable!("start-up reads health only")
        }

        fn apply_block_bytes(&self, _: Vec<u8>) -> Result<DrivenBlock, DriverError> {
            unreachable!("start-up reads health only")
        }

        fn choose_fork_bytes(&self, _: u64, _: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
            unreachable!("start-up reads health only")
        }

        fn reorg_or_restore_bytes(&self, _: u64, _: Vec<Vec<u8>>, _: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
            unreachable!("start-up reads health only")
        }

        fn build_template(&self, _: Vec<u8>, _: usize) -> Result<DrivenTemplate, DriverError> {
            unreachable!("start-up reads health only")
        }

        fn health(&self) -> Result<DriverHealth, DriverError> {
            let n = self.asks.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if n < self.busy_first {
                return Err(DriverError::Unavailable(format!(
                    "{}a Health request is already queued behind a long command",
                    tari_core::chain_storage::chain_model_driver::HEALTH_BUSY_PREFIX
                )));
            }
            self.then.clone().map_err(DriverError::Unavailable)
        }
    }

    /// Story 2.17 (DW-330), red before: another Health is held in flight while the gate runs. The gate waits for ITS OWN answer and
    /// gets the engine's real one (Healthy), so start-up goes on. Before the fix the first "busy" read was `Unavailable` and 115.
    #[tokio::test]
    async fn the_startup_gate_waits_out_a_busy_health_and_returns_the_engines_real_answer() {
        let (chain_model, driver) = BusyThen::handle(3, Ok(DriverHealth::Healthy));
        let status = read_startup_status(chain_model.clone(), 10, std::time::Duration::from_millis(5)).await;
        assert_eq!(status, ChainModelStatus::Healthy);
        assert_eq!(driver.asks.load(std::sync::atomic::Ordering::SeqCst), 4, "three busy, then its own answer");
        let (_server, handler) = ReadinessGrpcServer::new();
        let (chain_model, _) = BusyThen::handle(2, Ok(DriverHealth::Healthy));
        assert!(send_startup_chain_model_status(chain_model, &handler).await.is_ok(), "start-up is not ended by a busy Health");
        assert_eq!(handler.readiness_tx.borrow().status, Some(ReadinessStatusEnum::State(ReadinessState::Ready.into())));
    }

    /// Story 2.17: a busy engine is NEVER read as Healthy. One that stays busy past the bound is `Unavailable`, and start-up stops
    /// with 115 as before; the number of asks is the bound.
    #[tokio::test]
    async fn a_health_that_stays_busy_past_the_bound_is_unavailable_and_stops_startup() {
        let (chain_model, driver) = BusyThen::handle(u32::MAX, Ok(DriverHealth::Healthy));
        let status = read_startup_status(chain_model, 6, std::time::Duration::from_millis(5)).await;
        assert!(matches!(status, ChainModelStatus::Unavailable(_)), "{status:?}");
        assert_eq!(driver.asks.load(std::sync::atomic::Ordering::SeqCst), 6, "asked the bounded number of times, no more");
        let (state, verdict) = startup_gate(&status);
        assert_eq!(state, Some(ReadinessState::ChainStatePoisoned));
        assert!(matches!(verdict.expect_err("stops").exit_code, ExitCode::DbInconsistentState));
    }

    /// Story 2.17: a dead engine thread (or a silence past the timeout) is "unavailable" at ONCE, not waited on; a poisoned or a
    /// stuck engine is its own answer, also at once.
    #[tokio::test]
    async fn a_dead_engine_and_a_poisoned_one_are_not_waited_on() {
        // A long pause, bounded by a timeout: a regression that waited here fails in seconds instead of hanging the suite.
        let wait = std::time::Duration::from_secs(10);
        let (chain_model, driver) = BusyThen::handle(0, Err("the chain-model thread is gone".into()));
        let status = tokio::time::timeout(wait, read_startup_status(chain_model, 50, std::time::Duration::from_secs(3600)))
            .await
            .expect("a dead thread is not waited on");
        assert!(matches!(status, ChainModelStatus::Unavailable(_)), "{status:?}");
        assert_eq!(driver.asks.load(std::sync::atomic::Ordering::SeqCst), 1);
        let (chain_model, driver) = BusyThen::handle(0, Ok(DriverHealth::Poisoned("bad".into())));
        let status = tokio::time::timeout(wait, read_startup_status(chain_model, 50, std::time::Duration::from_secs(3600)))
            .await
            .expect("a poisoned engine is not waited on");
        assert!(matches!(status, ChainModelStatus::Poisoned(_)), "{status:?}");
        assert_eq!(driver.asks.load(std::sync::atomic::Ordering::SeqCst), 1);
        // Stuck is an answer too (the gate lets it through): returned at once, not waited on.
        let (chain_model, driver) = BusyThen::handle(0, Ok(DriverHealth::Stuck("behind".into())));
        let status = tokio::time::timeout(wait, read_startup_status(chain_model, 50, std::time::Duration::from_secs(3600)))
            .await
            .expect("a stuck engine is not waited on");
        assert!(matches!(status, ChainModelStatus::Stuck(_)), "{status:?}");
        assert_eq!(driver.asks.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    /// D-119 §3.2, the trigger's own Healthy check: an engine WITH a tip that is Stuck (which the start-up gate lets through),
    /// Poisoned or not answering leaves the legacy `db` on disk and writes no marker. The empty-engine and Healthy cases are
    /// `cutover.rs`'s own tests.
    #[tokio::test]
    async fn retirement_never_runs_on_an_engine_with_a_tip_that_is_not_healthy() {
        use crate::{
            cutover::{retire_legacy_if_present, CutoverOutcome, RetireOutcome},
            legacy_retirement::{self, MarkerState},
        };
        for health in [
            Ok(DriverHealth::Stuck("behind".into())),
            Ok(DriverHealth::Poisoned("bad".into())),
            Err("no answer".to_string()),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let (data, db) = (dir.path().join("data"), dir.path().join("data").join("db"));
            std::fs::create_dir_all(&db).unwrap();
            std::fs::write(db.join("data.mdb"), b"legacy").unwrap();
            let chain_model = ChainModelHandle::default();
            chain_model.set(Arc::new(TipAndHealth(health.clone())));
            let outcome = CutoverOutcome::AlreadyCutOver { height: 5 };
            let retired = retire_legacy_if_present(&chain_model, &data, &db, MarkerState::Absent, &outcome).await.unwrap();
            assert_eq!(retired, RetireOutcome::NotReady, "{health:?}");
            assert!(db.join("data.mdb").exists(), "{health:?}: the legacy db is untouched");
            assert!(!data.join(legacy_retirement::PENDING_MARKER).exists(), "{health:?}");
            assert!(!data.join(legacy_retirement::RETIRED_MARKER).exists(), "{health:?}");
        }
    }

    /// DW-230 (c), the WIRING and not only the decision: what the start-up actually SENDS to the readiness status for each status
    /// of the model in the slot, and whether it stops. A poisoned or silent engine never reads as READY; a stuck one says 91 and
    /// carries on; no model and a healthy one send READY.
    #[tokio::test]
    async fn the_startup_sends_what_the_model_in_the_slot_says_instead_of_ready() {
        let cases: Vec<(Option<Result<DriverHealth, String>>, ReadinessState, bool)> = vec![
            (None, ReadinessState::Ready, true),
            (Some(Ok(DriverHealth::Healthy)), ReadinessState::Ready, true),
            (Some(Ok(DriverHealth::Stuck("behind".into()))), ReadinessState::ChainStateStuck, true),
            (Some(Ok(DriverHealth::Poisoned("bad".into()))), ReadinessState::ChainStatePoisoned, false),
            (Some(Err("no answer".into())), ReadinessState::ChainStatePoisoned, false),
        ];
        for (health, want, starts) in cases {
            let chain_model = ChainModelHandle::default();
            if let Some(h) = health.clone() {
                chain_model.set(Arc::new(HealthOnly(h)));
            }
            let (_server, handler) = ReadinessGrpcServer::new();
            let verdict = send_startup_chain_model_status(chain_model.clone(), &handler).await;
            let sent = handler.readiness_tx.borrow().status.clone();
            assert_eq!(sent, Some(ReadinessStatusEnum::State(want.into())), "{health:?}");
            assert_eq!(verdict.is_ok(), starts, "{health:?}");
            if let Err(e) = verdict {
                assert!(matches!(e.exit_code, ExitCode::DbInconsistentState), "{e}");
            }
        }
    }

    #[test]
    fn a_directory_with_no_sidecar_is_not_poisoned_and_one_with_a_sidecar_is_not_started_over() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(check_not_poisoned(dir.path()), Ok(()));
        assert_eq!(check_not_poisoned(&dir.path().join("does-not-exist")), Ok(()), "no state is not a poisoned state");
        PoisonSidecar::in_dir(dir.path()).write("the rebuild from the store failed", Some(41)).unwrap();
        let reason = check_not_poisoned(dir.path()).expect_err("a poisoned state");
        assert!(reason.contains("the rebuild from the store failed") && reason.contains("height 41"), "{reason}");
        let e = poisoned_exit(dir.path(), &reason);
        let text = e.to_string();
        assert!(text.contains("--repair-agc-state") && text.contains("--confirm-repair") && text.contains("will not start"), "{text}");
    }

    #[test]
    fn health_maps_to_readiness_and_stuck_is_not_poisoned() {
        use tari_core::chain_storage::agc_state::StuckReport;
        assert_eq!(readiness_for(&StateHealth::Healthy), None);
        assert_eq!(readiness_for(&StateHealth::Poisoned("x".into())), Some(ReadinessState::ChainStatePoisoned));
        let report = StuckReport {
            tip_height: 1, fork_height: 0, branch_len: 1, floor: 0, reason: String::new(), refusals: 1,
            branch_work: 1, branch_tip_height: 1, branch_tip_hash: [0; 32], fork_hash: [0; 32],
        };
        assert_eq!(readiness_for(&StateHealth::Stuck(report)), Some(ReadinessState::ChainStateStuck));
        assert_eq!(ReadinessState::ChainStateStuck as i32, 91);
    }

    #[test]
    fn the_status_maps_to_readiness_and_an_engine_that_does_not_answer_is_never_healthy() {
        assert_eq!(readiness_for_status(&ChainModelStatus::NoChainModel), None);
        assert_eq!(readiness_for_status(&ChainModelStatus::Healthy), None);
        assert_eq!(readiness_for_status(&ChainModelStatus::Stuck("x".into())), Some(ReadinessState::ChainStateStuck));
        assert_eq!(readiness_for_status(&ChainModelStatus::Poisoned("x".into())), Some(ReadinessState::ChainStatePoisoned));
        assert!(readiness_for_status(&ChainModelStatus::Unavailable("gone".into())).is_some(), "silence is not health");
    }

    #[test]
    fn the_startup_gate_decides_every_status() {
        let (state, verdict) = startup_gate(&ChainModelStatus::NoChainModel);
        assert!(state.is_none() && verdict.is_ok(), "no model: READY");
        let (state, verdict) = startup_gate(&ChainModelStatus::Healthy);
        assert!(state.is_none() && verdict.is_ok(), "healthy: READY");
        let (state, verdict) = startup_gate(&ChainModelStatus::Stuck("s".into()));
        assert_eq!(state, Some(ReadinessState::ChainStateStuck));
        assert!(verdict.is_ok(), "stuck: says so and continues");
        for bad in [ChainModelStatus::Poisoned("p".into()), ChainModelStatus::Unavailable("u".into())] {
            let (state, verdict) = startup_gate(&bad);
            assert_eq!(state, Some(ReadinessState::ChainStatePoisoned), "{bad:?}");
            assert_ne!(state, Some(ReadinessState::Ready));
            let e = verdict.expect_err("start-up ends");
            assert!(matches!(e.exit_code, ExitCode::DbInconsistentState), "{bad:?}");
        }
    }

    /// A NON-default `LMDBConfig` reaches the repair command's store (D-95 (c)): passing `Default` would give another map size.
    #[test]
    fn the_repair_store_is_opened_with_the_nodes_lmdb_config() {
        let dir = tempfile::tempdir().unwrap();
        let small = LMDBConfig::new_from_mb(16, 16, 4, false, 10_000_000_000);
        assert_ne!(small.init_size_bytes(), LMDBConfig::default().init_size_bytes());
        drop(LmdbAtomicStore::open(dir.path(), small.clone()).unwrap());
        let store = open_store(dir.path(), small.clone()).expect("open");
        assert_eq!(store.map_size_bytes().unwrap(), small.init_size_bytes());
        drop(store);
        let other = open_store(dir.path(), LMDBConfig::default()).expect("open");
        assert_ne!(other.map_size_bytes().unwrap(), small.init_size_bytes(), "Default gives a different map");
    }

    #[test]
    fn the_command_refuses_a_directory_with_no_state_and_never_creates_one() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("agc_state");
        let e = run_repair_command(Network::LocalNet, &missing, 3, None, LMDBConfig::default()).expect_err("nothing there");
        assert!(e.to_string().contains("nothing to repair"), "{e}");
        assert!(matches!(e.exit_code, ExitCode::InputError), "a refusal is an input error: {e}");
        assert!(!missing.exists(), "a dry run over nothing creates nothing");
    }

    /// Story 28.9: another store format has the same cure; a failure that moving the directory aside does not cure names no command.
    #[test]
    fn story_28_9_only_another_genesis_or_format_names_the_command() {
        let format = ChainModelError::State(AgcStateError::FormatMismatch { found: Some(15), expected: 16 });
        let again = start_again(Path::new("/srv/agc/data"), &format).expect("a command");
        assert_eq!(again.command, "mv -- '/srv/agc/data' '/srv/agc/data.format-15'");
        assert!(start_again(Path::new("/srv/agc/data"), &ChainModelError::Unavailable("gone".into())).is_none());
    }
}
