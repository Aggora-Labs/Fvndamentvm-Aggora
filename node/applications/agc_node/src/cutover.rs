// Copyright 2026. The AggoraCoin Project
//
// Story 2.6h (D-106 section 4 item 5): **the cutover**: the one place a node whose network runs the AGC note model gives its other
// chain model a genesis. `ChainModelHost::start` (builder.rs) only OPENS the engine's store; a store with no tip has no chain.
// This module is the single caller of `apply_genesis` in the node, and DW-237's guard in the engine (Story 2.6k) makes a second
// call a refusal rather than a second genesis.
//
// ## The rule (D-106 section 4 item 5, amended by D-119 to a PRESENCE rule)
//
// Flag true and the engine has no tip is a FRESH genesis only if there is no unretired legacy `db` directory beside it. One that
// is there is a node that used to run the legacy chain: giving it a fresh AGC genesis silently would orphan whatever that chain was,
// so the node REFUSES unless the operator passes `--confirm-fresh-genesis` (a switch). Nothing in `applications/` opens the legacy
// `db` any more (Story 2.13), so the old comparison of heights is not possible and the rule asks the one fact the node can read:
// is the directory there? "Unretired" is `legacy_retirement::startup_check` returning `Absent` AND the directory existing.
// An engine that already has a tip is already cut over: nothing is applied and nothing is asked.
//
// ## The retirement trigger (DW-299, moved here by D-119)
//
// [`retire_legacy_if_present`] runs AFTER the chain model is installed and `agc_state` reports Healthy with a genesis: an unretired
// legacy `db` is then retired (deleted behind the marker, `legacy_retirement.rs`). NEVER on an empty engine, and NEVER on the start
// that wrote the genesis (D-114 section 4: "a single boot is not evidence"): confirming a fresh genesis abandons the legacy chain, and
// the NEXT healthy start deletes it.
use std::path::Path;

use log::*;
use tari_common::exit_codes::{ExitCode, ExitError};
use tari_core::chain_storage::chain_model_driver::{ChainModelHandle, ChainModelStatus};

use crate::legacy_retirement::{self, MarkerState};

const LOG_TARGET: &str = "agc::cutover";

/// What the cutover did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CutoverOutcome {
    /// The chain-model slot is empty (no model was installed): nothing was done.
    NotApplicable,
    /// The engine already had a tip: it was cut over on an earlier start. Nothing was applied.
    AlreadyCutOver { height: u64 },
    /// The engine had no tip and the AGC genesis was written, at this height (0).
    FreshGenesis { height: u64 },
}

/// What to do, as a pure function of the three facts (so the rule is tested without a database).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    AlreadyCutOver { height: u64 },
    ApplyGenesis,
    /// Refuse: an unretired legacy `db` is present and the operator did not confirm.
    Refuse,
}

/// `engine_tip`: the engine's tip height, `None` before its genesis. `legacy_present`: an unretired legacy `db` directory exists.
/// `confirmed`: the operator passed `--confirm-fresh-genesis`.
pub fn decide(engine_tip: Option<u64>, legacy_present: bool, confirmed: bool) -> Decision {
    match engine_tip {
        Some(height) => Decision::AlreadyCutOver { height },
        None if !legacy_present || confirmed => Decision::ApplyGenesis,
        None => Decision::Refuse,
    }
}

fn exit(msg: String) -> ExitError {
    ExitError::new(ExitCode::DatabaseError, msg)
}

/// True when a legacy `db` directory exists that has not been retired.
fn legacy_present(marker: MarkerState, legacy_db: &Path) -> Result<bool, ExitError> {
    if marker == MarkerState::Retired {
        return Ok(false);
    }
    legacy_db
        .try_exists()
        .map_err(|e| exit(format!("cannot read whether the legacy database {} exists: {e}", legacy_db.display())))
}

/// Run the cutover. Blocks on the engine's thread, so it runs under `spawn_blocking`.
pub async fn run_cutover(
    chain_model: &ChainModelHandle,
    legacy_db: &Path,
    marker: MarkerState,
    confirm_fresh_genesis: bool,
) -> Result<CutoverOutcome, ExitError> {
    if !chain_model.is_set() {
        if confirm_fresh_genesis {
            warn!(target: LOG_TARGET, "--confirm-fresh-genesis ignored: this network does not run the AGC note model");
        }
        return Ok(CutoverOutcome::NotApplicable);
    }
    let present = legacy_present(marker, legacy_db)?;
    let tip_model = chain_model.clone();
    let tip = tokio::task::spawn_blocking(move || tip_model.tip())
        .await
        .map_err(|e| exit(format!("the cutover task failed: {e}")))?
        .map_err(|e| exit(format!("cannot read the AGC chain state's tip: {e}")))?;
    match decide(tip.map(|t| t.height), present, confirm_fresh_genesis) {
        Decision::AlreadyCutOver { height } => {
            if confirm_fresh_genesis {
                warn!(target: LOG_TARGET, "--confirm-fresh-genesis ignored: the AGC chain state already holds a chain to height {height}");
            }
            info!(target: LOG_TARGET, "AGC chain state already holds a chain to height {height}: no genesis applied");
            Ok(CutoverOutcome::AlreadyCutOver { height })
        },
        Decision::Refuse => Err(exit(format!(
            "this network runs the AGC note model, the AGC chain state is empty, but a legacy database is present at {}: starting a \
             fresh AGC chain beside it is not something this node does silently. If the legacy data is to be abandoned, restart with \
             --confirm-fresh-genesis. Confirming abandons it: the next healthy start retires (deletes) {}",
            legacy_db.display(),
            legacy_db.display()
        ))),
        Decision::ApplyGenesis => {
            let genesis_model = chain_model.clone();
            let block = tokio::task::spawn_blocking(move || genesis_model.apply_genesis())
                .await
                .map_err(|e| exit(format!("the cutover task failed: {e}")))?
                .map_err(|e| exit(format!("the AGC genesis was refused: {e}")))?;
            info!(target: LOG_TARGET, "AGC genesis applied: height {}, hash {}", block.height, block.hash);
            Ok(CutoverOutcome::FreshGenesis { height: block.height })
        },
    }
}

/// What the retirement trigger did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RetireOutcome {
    /// Nothing to retire: no AGC model, an already-retired node, or no legacy `db` directory.
    Nothing,
    /// The engine has no genesis or is not Healthy: nothing was touched.
    NotReady,
    /// The genesis was written by THIS start: nothing was touched, and the next healthy start retires the legacy `db` (D-114 section 4).
    NextStart,
    /// The legacy `db` was retired by this start.
    Retired,
}

/// **DW-299's trigger (D-119).** Call it after the chain model is installed and the start-up status gate passed, with what
/// [`run_cutover`] did on THIS start. An unretired legacy `db` is retired only when the engine has a genesis and is Healthy, never on
/// an empty engine, and never on the start that wrote the genesis (`FreshGenesis`): D-114 section 4 allows it only on a LATER start.
pub async fn retire_legacy_if_present(
    chain_model: &ChainModelHandle,
    data_dir: &Path,
    legacy_db: &Path,
    marker: MarkerState,
    cutover: &CutoverOutcome,
) -> Result<RetireOutcome, ExitError> {
    if !chain_model.is_set() || !legacy_present(marker, legacy_db)? {
        return Ok(RetireOutcome::Nothing);
    }
    if matches!(cutover, CutoverOutcome::FreshGenesis { .. }) {
        info!(
            target: LOG_TARGET,
            "the legacy database at {} is abandoned and NOT retired by this start: the next healthy start retires (deletes) it",
            legacy_db.display()
        );
        return Ok(RetireOutcome::NextStart);
    }
    let model = chain_model.clone();
    let (tip, status) = tokio::task::spawn_blocking(move || (model.tip(), model.status()))
        .await
        .map_err(|e| exit(format!("the retirement task failed: {e}")))?;
    let tip = tip.map_err(|e| exit(format!("cannot read the AGC chain state's tip: {e}")))?;
    let healthy = status == ChainModelStatus::Healthy;
    if tip.is_none() || !healthy {
        warn!(
            target: LOG_TARGET,
            "the legacy database at {} is not retired: the AGC chain state has {} (status {status:?})",
            legacy_db.display(),
            if tip.is_none() { "no genesis" } else { "a tip but is not Healthy" }
        );
        return Ok(RetireOutcome::NotReady);
    }
    info!(target: LOG_TARGET, "retiring (deleting) the legacy database at {}", legacy_db.display());
    // A recursive delete is blocking filesystem work: off the async executor, like the engine calls above.
    let (data_dir, legacy) = (data_dir.to_path_buf(), legacy_db.to_path_buf());
    let height = tip.map(|t| t.height);
    tokio::task::spawn_blocking(move || legacy_retirement::retire_legacy_db(&data_dir, &legacy, height, healthy))
        .await
        .map_err(|e| exit(format!("the retirement task failed: {e}")))?
        .map_err(|e| ExitError::new(ExitCode::DatabaseError, e))?;
    info!(target: LOG_TARGET, "the legacy database at {} is retired", legacy_db.display());
    Ok(RetireOutcome::Retired)
}

#[cfg(test)]
mod tests {
    use tari_common::configuration::Network;
    use tari_core::{chain_storage::agc_selector::ChainModelHost, consensus::BaseNodeConsensusManager};
    use tari_storage::lmdb_store::LMDBConfig;
    use tari_transaction_components::consensus::ConsensusConstantsBuilder;

    use super::*;

    const NET: Network = Network::LocalNet;

    fn rules() -> BaseNodeConsensusManager {
        BaseNodeConsensusManager::builder(NET)
            .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
            .build()
            .expect("rules")
    }

    /// `<root>/data/agc_state` (the engine's store) and a legacy `db` path (created only when `with_legacy`).
    fn node(root: &Path, with_legacy: bool) -> (std::path::PathBuf, std::path::PathBuf) {
        let data = root.join("data");
        let db = data.join("db");
        std::fs::create_dir_all(&data).unwrap();
        if with_legacy {
            std::fs::create_dir_all(&db).unwrap();
            std::fs::write(db.join("data.mdb"), b"legacy").unwrap();
        }
        (data, db)
    }

    fn engine(data: &Path) -> ChainModelHandle {
        let handle = ChainModelHandle::default();
        let host = ChainModelHost::start(NET, rules(), data, LMDBConfig::default(), tari_core::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
        handle.set(std::sync::Arc::new(host));
        handle
    }

    /// The rule as a table: an engine with a tip is never given a second genesis, whatever the legacy side holds; no legacy `db`
    /// is a fresh start; a legacy `db` is refused unless the operator confirmed.
    #[test]
    fn the_rule_is_a_table() {
        assert_eq!(decide(Some(7), false, false), Decision::AlreadyCutOver { height: 7 });
        assert_eq!(decide(Some(0), true, false), Decision::AlreadyCutOver { height: 0 });
        assert_eq!(decide(Some(7), true, true), Decision::AlreadyCutOver { height: 7 });
        assert_eq!(decide(None, false, false), Decision::ApplyGenesis);
        assert_eq!(decide(None, false, true), Decision::ApplyGenesis);
        assert_eq!(decide(None, true, false), Decision::Refuse);
        assert_eq!(decide(None, true, true), Decision::ApplyGenesis);
    }

    /// A legacy node (empty slot): nothing happens and nothing is opened.
    #[tokio::test]
    async fn a_legacy_node_is_not_cut_over() {
        let cm = ChainModelHandle::default();
        let dir = tempfile::tempdir().unwrap();
        let (_, db) = node(dir.path(), true);
        assert_eq!(run_cutover(&cm, &db, MarkerState::Absent, false).await.unwrap(), CutoverOutcome::NotApplicable);
    }

    /// A fresh node: genesis is written once; a restart (the same store, a new host) is `AlreadyCutOver` and writes nothing; the
    /// tip is the same genesis the whole time.
    #[tokio::test]
    async fn a_fresh_node_gets_one_genesis_and_a_restart_gets_none() {
        let dir = tempfile::tempdir().unwrap();
        let (data, db) = node(dir.path(), false);
        let cm = engine(&data);
        assert!(cm.tip().unwrap().is_none(), "an opened engine has no chain yet");
        assert_eq!(
            run_cutover(&cm, &db, MarkerState::Absent, false).await.unwrap(),
            CutoverOutcome::FreshGenesis { height: 0 }
        );
        let tip = cm.tip().unwrap().expect("a tip");
        assert_eq!(tip.height, 0);
        // The same process asks again: the engine has a tip, so no second genesis is attempted.
        assert_eq!(
            run_cutover(&cm, &db, MarkerState::Absent, false).await.unwrap(),
            CutoverOutcome::AlreadyCutOver { height: 0 }
        );
        assert_eq!(cm.tip().unwrap().unwrap(), tip);
        // And the engine itself refuses a second `apply_genesis` (DW-237): the guard the cutover leans on.
        assert!(cm.apply_genesis().is_err(), "a second genesis is a refusal");
        drop(cm);
        // A restart: a new host over the SAME store.
        let cm = engine(&data);
        assert_eq!(
            run_cutover(&cm, &db, MarkerState::Absent, false).await.unwrap(),
            CutoverOutcome::AlreadyCutOver { height: 0 }
        );
        assert_eq!(cm.tip().unwrap().unwrap(), tip);
    }

    /// A legacy `db` directory with an EMPTY engine: the node refuses (naming the path and the switch), the engine stays empty, and
    /// the same call with the switch writes the genesis. Changed by D-119 from a height comparison to presence.
    #[tokio::test]
    async fn a_legacy_chain_beside_an_empty_engine_is_refused_until_confirmed() {
        let dir = tempfile::tempdir().unwrap();
        let (data, db) = node(dir.path(), true);
        let cm = engine(&data);
        let e = run_cutover(&cm, &db, MarkerState::Absent, false).await.expect_err("a legacy chain is not silently abandoned");
        let msg = e.to_string();
        assert!(msg.contains("--confirm-fresh-genesis") && msg.contains(&db.display().to_string()), "{msg}");
        assert!(msg.contains("retires (deletes)"), "{msg}");
        assert!(cm.tip().unwrap().is_none(), "a refusal writes no genesis");
        assert_eq!(
            run_cutover(&cm, &db, MarkerState::Absent, true).await.unwrap(),
            CutoverOutcome::FreshGenesis { height: 0 }
        );
        assert_eq!(cm.tip().unwrap().expect("a tip").height, 0);
    }

    /// Any `db` directory counts, including one holding only a Tari genesis or only headers (D-119: stricter than the height rule,
    /// nothing is read from it). A RETIRED marker means the directory is not "present" even if something re-created it.
    #[tokio::test]
    async fn legacy_headers_without_blocks_count_as_a_chain() {
        let dir = tempfile::tempdir().unwrap();
        let (data, db) = node(dir.path(), true);
        std::fs::write(db.join("lock.mdb"), b"headers only").unwrap();
        let cm = engine(&data);
        run_cutover(&cm, &db, MarkerState::Absent, false).await.expect_err("a db directory is a chain");
        assert!(cm.tip().unwrap().is_none());
        assert_eq!(
            run_cutover(&cm, &db, MarkerState::Absent, true).await.unwrap(),
            CutoverOutcome::FreshGenesis { height: 0 }
        );
    }

    /// D-119 §3.4: retirement fires on a Healthy engine with a legacy `db`, and a second start is a no-op (`Retired`). D-114 §4:
    /// NOT on the start that confirmed and wrote the genesis; the next healthy start (a new host over the same store) retires it.
    #[tokio::test]
    async fn retirement_fires_on_a_healthy_engine_and_a_second_start_is_a_no_op() {
        let dir = tempfile::tempdir().unwrap();
        let (data, db) = node(dir.path(), true);
        let cm = engine(&data);
        // The confirming start: genesis written, the legacy db abandoned but left on disk, no marker written.
        let first = run_cutover(&cm, &db, MarkerState::Absent, true).await.unwrap();
        assert_eq!(first, CutoverOutcome::FreshGenesis { height: 0 });
        assert_eq!(
            retire_legacy_if_present(&cm, &data, &db, MarkerState::Absent, &first).await.unwrap(),
            RetireOutcome::NextStart
        );
        assert!(db.join("data.mdb").exists(), "the start that wrote the genesis deletes nothing");
        assert!(!data.join(legacy_retirement::PENDING_MARKER).exists());
        assert!(!data.join(legacy_retirement::RETIRED_MARKER).exists());
        drop(cm);
        // The next start: the engine has a tip and is Healthy, so the legacy db is retired.
        let marker = legacy_retirement::startup_check(&data, &db).unwrap();
        assert_eq!(marker, MarkerState::Absent);
        let cm = engine(&data);
        let second = run_cutover(&cm, &db, marker, false).await.unwrap();
        assert_eq!(second, CutoverOutcome::AlreadyCutOver { height: 0 });
        assert_eq!(
            retire_legacy_if_present(&cm, &data, &db, marker, &second).await.unwrap(),
            RetireOutcome::Retired
        );
        assert!(!db.exists(), "the legacy db is gone");
        drop(cm);
        // The third start: the check says Retired, the cutover finds a tip, and the trigger does nothing.
        let marker = legacy_retirement::startup_check(&data, &db).unwrap();
        assert_eq!(marker, MarkerState::Retired);
        let cm = engine(&data);
        let third = run_cutover(&cm, &db, marker, false).await.unwrap();
        assert_eq!(third, CutoverOutcome::AlreadyCutOver { height: 0 });
        assert_eq!(retire_legacy_if_present(&cm, &data, &db, marker, &third).await.unwrap(), RetireOutcome::Nothing);
    }

    /// A RETIRED marker overrides a re-created `db` directory: the cutover is not refused and the trigger leaves it alone. On a real
    /// start `legacy_retirement::startup_check` refuses this state first (`RetiredButLegacyDbPresent`), so the node never gets here:
    /// this pins `legacy_present`'s own guard, so that a caller that skipped the check still could not refuse or delete on it.
    #[tokio::test]
    async fn a_retired_marker_overrides_a_recreated_db_directory() {
        let dir = tempfile::tempdir().unwrap();
        let (data, db) = node(dir.path(), true);
        let cm = engine(&data);
        assert_eq!(
            run_cutover(&cm, &db, MarkerState::Retired, false).await.unwrap(),
            CutoverOutcome::FreshGenesis { height: 0 }
        );
        assert_eq!(
            retire_legacy_if_present(&cm, &data, &db, MarkerState::Retired, &CutoverOutcome::AlreadyCutOver { height: 0 })
                .await
                .unwrap(),
            RetireOutcome::Nothing
        );
        assert!(db.join("data.mdb").exists(), "the re-created directory is left alone");
    }

    /// D-119 §3.2: NEVER on an empty engine. The legacy `db` is untouched and no marker is written.
    #[tokio::test]
    async fn retirement_never_runs_on_an_empty_engine() {
        let dir = tempfile::tempdir().unwrap();
        let (data, db) = node(dir.path(), true);
        let cm = engine(&data);
        assert!(cm.tip().unwrap().is_none());
        assert_eq!(
            retire_legacy_if_present(&cm, &data, &db, MarkerState::Absent, &CutoverOutcome::AlreadyCutOver { height: 0 })
                .await
                .unwrap(),
            RetireOutcome::NotReady
        );
        assert!(db.join("data.mdb").exists(), "the legacy db is untouched");
        assert!(!data.join(legacy_retirement::PENDING_MARKER).exists());
        // And a node with no AGC model (empty slot) never retires anything either.
        let none = ChainModelHandle::default();
        assert_eq!(
            retire_legacy_if_present(&none, &data, &db, MarkerState::Absent, &CutoverOutcome::NotApplicable)
                .await
                .unwrap(),
            RetireOutcome::Nothing
        );
        assert!(db.join("data.mdb").exists());
    }
}
