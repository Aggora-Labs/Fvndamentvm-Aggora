// Copyright 2026. The AggoraCoin Project
//
// Story 2.6n (D-106 section 4 items 3-4, D-112 input 2): **the legacy-database retirement marker.** Written FIRST, before any
// code able to open the legacy `db` is removed (Story 2.6t), because a marker written after the deletion protects nothing.
//
// ## The order (D-106 section 4 item 3), every step idempotent
//
// 1. write `legacy.retired.pending` (fsync file, then directory);
// 2. delete the legacy `db` directory (and fsync the data directory);
// 3. write `legacy.retired` (fsync file, then directory).
//
// Retirement is allowed only when `agc_state` holds a genesis and is Healthy ([`retire_legacy_db`] takes both as arguments, so a
// caller cannot reach step 1 without having asked). A kill between any two steps leaves a node that [`startup_check`] either
// finishes (pending, no retired: it deletes the rest and writes `retired`) or refuses with a NAMED error (item 4):
//
// | on disk at start                          | result                                                           |
// |-------------------------------------------|------------------------------------------------------------------|
// | neither marker                            | `Absent`: nothing to do                                          |
// | `pending`, no `retired`, `agc_state` there | finish the delete, write `retired`: `Retired`                    |
// | `pending`, no `retired`, `agc_state` gone  | REFUSE (`PendingButAgcStateAbsent`): the legacy `db` is the only copy left, so it is not deleted |
// | `retired`, legacy `db` present            | REFUSE (`RetiredButLegacyDbPresent`)                             |
// | `retired`, `agc_state` absent             | REFUSE (`RetiredButAgcStateAbsent`): NEVER a silent restart from genesis |
// | `retired`, no legacy `db`, `agc_state` there | `Retired`                                                     |
//
// **The trigger is wired (DW-299, moved to Story 2.13 by D-119):** `cutover::retire_legacy_if_present` calls [`retire_legacy_db`] once
// the chain model is installed, `agc_state` is Healthy and holds a genesis, and an unretired legacy `db` directory is present.
// Nothing in the node opens the legacy `db` any more, so the delete cannot meet an open LMDB environment. [`startup_check`] runs
// before anything else at start and feeds the cutover's presence rule.
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

use log::*;
use tari_core::chain_storage::agc_selector::agc_state_dir_in;

const LOG_TARGET: &str = "agc::legacy_retirement";

/// The first marker: retirement was begun. Without `RETIRED_MARKER` beside it, the delete is unfinished.
pub const PENDING_MARKER: &str = "legacy.retired.pending";
/// The second marker: the legacy `db` is gone and stays gone.
pub const RETIRED_MARKER: &str = "legacy.retired";

/// What the start found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkerState {
    /// No marker: the legacy `db` has not been retired.
    Absent,
    /// The legacy `db` is retired (an unfinished retirement was finished by this very check if it had to be).
    Retired,
}

/// The steps of a retirement, in order. A test stops a run after one to stand in for a kill there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    WritePending,
    DeleteLegacyDb,
    WriteRetired,
}

/// Why a start, or a retirement, is refused. Every message names what to look at.
#[derive(Debug, thiserror::Error)]
pub enum RetirementError {
    #[error(
        "the legacy database was retired ({RETIRED_MARKER} exists in {data_dir}) but a legacy database is present at {legacy_db}: \
         refusing to start. Something re-created it, or it was restored from a backup; remove it by hand only if you are sure \
         the AGC chain state is the chain you want"
    )]
    RetiredButLegacyDbPresent { data_dir: PathBuf, legacy_db: PathBuf },
    #[error(
        "the legacy database was retired ({RETIRED_MARKER} exists in {data_dir}) but the AGC chain state {agc_state} is absent: \
         refusing to start, and NOT starting a new chain from genesis. Restore {agc_state} from a backup or resync"
    )]
    RetiredButAgcStateAbsent { data_dir: PathBuf, agc_state: PathBuf },
    #[error(
        "a legacy-database retirement was begun ({PENDING_MARKER} exists in {data_dir}) but the AGC chain state {agc_state} is \
         absent: refusing to finish deleting the legacy database, which would then be the only copy of any chain left"
    )]
    PendingButAgcStateAbsent { data_dir: PathBuf, agc_state: PathBuf },
    #[error("the AGC chain state is not ready for the legacy database to be retired: {0}")]
    NotReady(String),
    #[error("legacy-database retirement failed on {path}: {source}")]
    Io { path: PathBuf, source: io::Error },
}

fn io_err(path: &Path) -> impl FnOnce(io::Error) -> RetirementError + '_ {
    move |source| RetirementError::Io { path: path.to_path_buf(), source }
}

/// Write `name` in `dir` durably: the file is fsynced, then the directory, so a marker that was acknowledged survives a power cut.
/// Idempotent: writing an existing marker rewrites the same bytes.
fn write_marker(dir: &Path, name: &str) -> Result<(), RetirementError> {
    let path = dir.join(name);
    let file = File::create(&path).map_err(io_err(&path))?;
    file.sync_all().map_err(io_err(&path))?;
    sync_dir(dir)
}

fn sync_dir(dir: &Path) -> Result<(), RetirementError> {
    File::open(dir).and_then(|d| d.sync_all()).map_err(io_err(dir))
}

/// A path with its symlinks and `..` resolved when it exists, so `starts_with` compares what is on disk; as given otherwise.
fn resolved(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Refuse a legacy path that is, or contains, the data directory, or that lies inside `agc_state`: deleting it would delete
/// the AGC chain.
fn check_legacy_path(data_dir: &Path, legacy_db: &Path) -> Result<(), RetirementError> {
    let (data, legacy, agc) = (resolved(data_dir), resolved(legacy_db), resolved(&agc_state_dir_in(data_dir)));
    if data.starts_with(&legacy) || legacy.starts_with(&agc) {
        return Err(RetirementError::NotReady(format!(
            "the legacy database path {} contains the data directory {} or lies inside the AGC chain state {}",
            legacy_db.display(),
            data_dir.display(),
            agc.display()
        )));
    }
    Ok(())
}

/// Delete the legacy `db` directory. A directory that is already gone (a retry after a kill) is success.
fn delete_legacy_db(data_dir: &Path, legacy_db: &Path) -> Result<(), RetirementError> {
    check_legacy_path(data_dir, legacy_db)?;
    match fs::remove_dir_all(legacy_db) {
        Ok(()) => {},
        Err(e) if e.kind() == io::ErrorKind::NotFound => {},
        Err(e) => return Err(RetirementError::Io { path: legacy_db.to_path_buf(), source: e }),
    }
    // The legacy `db` may sit outside `data_dir` (a configured `lmdb_path`): sync its parent as well as the data directory.
    if let Some(parent) = legacy_db.parent().filter(|p| p.is_dir()) {
        sync_dir(parent)?;
    }
    sync_dir(data_dir)
}

/// Run the retirement, stopping after `stop_after` if it is given (a test's stand-in for a kill; `None` is the real thing).
/// `engine_tip` is the AGC engine's tip height (`None` before its genesis) and `engine_healthy` whether it reported Healthy:
/// **without a genesis and a healthy engine no marker is written**.
pub fn retire_legacy_db_until(
    data_dir: &Path,
    legacy_db: &Path,
    engine_tip: Option<u64>,
    engine_healthy: bool,
    stop_after: Option<Step>,
) -> Result<(), RetirementError> {
    if engine_tip.is_none() {
        return Err(RetirementError::NotReady("it has no genesis".into()));
    }
    if !engine_healthy {
        return Err(RetirementError::NotReady("it is not Healthy".into()));
    }
    let agc_state = agc_state_dir_in(data_dir);
    if !agc_state.is_dir() {
        return Err(RetirementError::NotReady(format!("{} does not exist", agc_state.display())));
    }
    check_legacy_path(data_dir, legacy_db)?;
    write_marker(data_dir, PENDING_MARKER)?;
    if stop_after == Some(Step::WritePending) {
        return Ok(());
    }
    delete_legacy_db(data_dir, legacy_db)?;
    if stop_after == Some(Step::DeleteLegacyDb) {
        return Ok(());
    }
    write_marker(data_dir, RETIRED_MARKER)
}

/// Retire the legacy `db` (see the module comment for the order and the preconditions). Called by `cutover::retire_legacy_if_present` (D-119).
pub fn retire_legacy_db(
    data_dir: &Path,
    legacy_db: &Path,
    engine_tip: Option<u64>,
    engine_healthy: bool,
) -> Result<(), RetirementError> {
    retire_legacy_db_until(data_dir, legacy_db, engine_tip, engine_healthy, None)
}

/// **The start-up check, run BEFORE the legacy `db` is opened** (D-106 section 4 item 4; see the table in the module comment).
/// `pending` without `retired` is finished here; every refusal names its cause.
pub fn startup_check(data_dir: &Path, legacy_db: &Path) -> Result<MarkerState, RetirementError> {
    // `try_exists`: an unreadable marker is an error, never "absent" (which would let a retired node re-create the legacy `db`).
    let (retired_path, pending_path) = (data_dir.join(RETIRED_MARKER), data_dir.join(PENDING_MARKER));
    let retired = retired_path.try_exists().map_err(io_err(&retired_path))?;
    let pending = pending_path.try_exists().map_err(io_err(&pending_path))?;
    let agc_state = agc_state_dir_in(data_dir);
    if retired {
        if legacy_db.try_exists().map_err(io_err(legacy_db))? {
            return Err(RetirementError::RetiredButLegacyDbPresent {
                data_dir: data_dir.to_path_buf(),
                legacy_db: legacy_db.to_path_buf(),
            });
        }
        if !agc_state.is_dir() {
            return Err(RetirementError::RetiredButAgcStateAbsent { data_dir: data_dir.to_path_buf(), agc_state });
        }
        return Ok(MarkerState::Retired);
    }
    if pending {
        if !agc_state.is_dir() {
            return Err(RetirementError::PendingButAgcStateAbsent { data_dir: data_dir.to_path_buf(), agc_state });
        }
        warn!(
            target: LOG_TARGET,
            "{PENDING_MARKER} found in {}: finishing an interrupted retirement, deleting the legacy database at {}",
            data_dir.display(),
            legacy_db.display()
        );
        delete_legacy_db(data_dir, legacy_db)?;
        write_marker(data_dir, RETIRED_MARKER)?;
        info!(target: LOG_TARGET, "the legacy database at {} is retired", legacy_db.display());
        return Ok(MarkerState::Retired);
    }
    Ok(MarkerState::Absent)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A node directory: `<root>/data/{db/data.mdb, agc_state/data.mdb}` (the legacy `db` holds two files, so a half-deleted one
    /// can be built).
    fn node(root: &Path, with_agc_state: bool) -> (PathBuf, PathBuf) {
        let data = root.join("data");
        let db = data.join("db");
        fs::create_dir_all(&db).unwrap();
        fs::write(db.join("data.mdb"), b"legacy").unwrap();
        fs::write(db.join("lock.mdb"), b"lock").unwrap();
        if with_agc_state {
            fs::create_dir_all(agc_state_dir_in(&data)).unwrap();
            fs::write(agc_state_dir_in(&data).join("data.mdb"), b"agc").unwrap();
        }
        (data, db)
    }

    /// The whole run: three markers' worth of effects, in order, and a second start finds a retired node.
    #[test]
    fn a_full_retirement_leaves_no_legacy_db_and_a_retired_marker() {
        let dir = tempfile::tempdir().unwrap();
        let (data, db) = node(dir.path(), true);
        assert_eq!(startup_check(&data, &db).unwrap(), MarkerState::Absent, "no marker, no action");
        retire_legacy_db(&data, &db, Some(0), true).unwrap();
        assert!(!db.exists());
        assert!(data.join(PENDING_MARKER).exists() && data.join(RETIRED_MARKER).exists());
        assert_eq!(startup_check(&data, &db).unwrap(), MarkerState::Retired);
        // Idempotent: running the whole thing again changes nothing and fails nothing.
        retire_legacy_db(&data, &db, Some(0), true).unwrap();
        assert_eq!(startup_check(&data, &db).unwrap(), MarkerState::Retired);
        assert!(agc_state_dir_in(&data).join("data.mdb").exists(), "the AGC chain state is never touched");
    }

    /// No marker is written unless `agc_state` holds a genesis, is Healthy and exists on disk.
    #[test]
    fn retirement_is_refused_without_a_healthy_engine_with_a_genesis() {
        let dir = tempfile::tempdir().unwrap();
        let (data, db) = node(dir.path(), true);
        for (tip, healthy, why) in [(None, true, "genesis"), (Some(0), false, "Healthy")] {
            let e = retire_legacy_db(&data, &db, tip, healthy).expect_err(why);
            assert!(matches!(e, RetirementError::NotReady(ref m) if m.contains(why)), "{e}");
            assert!(db.exists() && !data.join(PENDING_MARKER).exists(), "nothing was written or deleted ({why})");
        }
        let dir2 = tempfile::tempdir().unwrap();
        let (data2, db2) = node(dir2.path(), false);
        assert!(matches!(retire_legacy_db(&data2, &db2, Some(0), true), Err(RetirementError::NotReady(_))));
        assert!(db2.exists() && !data2.join(PENDING_MARKER).exists());
    }

    /// **The kill tests (D-106 section 4 item 6): a kill between each pair of steps.** After each stop the node restarts
    /// (`startup_check`): it finishes the retirement or it refuses with a named error; never a state in which a start would open
    /// a half-retired node silently.
    #[test]
    fn a_kill_between_each_pair_of_steps_restarts_consistent() {
        // Killed after step 1: `pending`, the legacy db still whole. The restart finishes the delete and writes `retired`.
        let dir = tempfile::tempdir().unwrap();
        let (data, db) = node(dir.path(), true);
        retire_legacy_db_until(&data, &db, Some(0), true, Some(Step::WritePending)).unwrap();
        assert!(data.join(PENDING_MARKER).exists() && !data.join(RETIRED_MARKER).exists() && db.exists());
        assert_eq!(startup_check(&data, &db).unwrap(), MarkerState::Retired, "pending without retired finishes the delete");
        assert!(!db.exists() && data.join(RETIRED_MARKER).exists());

        // Killed MID-delete: `pending`, the legacy db half gone (one file removed). Same answer.
        let dir = tempfile::tempdir().unwrap();
        let (data, db) = node(dir.path(), true);
        retire_legacy_db_until(&data, &db, Some(0), true, Some(Step::WritePending)).unwrap();
        fs::remove_file(db.join("lock.mdb")).unwrap();
        assert_eq!(startup_check(&data, &db).unwrap(), MarkerState::Retired);
        assert!(!db.exists() && data.join(RETIRED_MARKER).exists());

        // Killed after step 2: `pending`, the legacy db gone, no `retired`. The restart writes `retired`.
        let dir = tempfile::tempdir().unwrap();
        let (data, db) = node(dir.path(), true);
        retire_legacy_db_until(&data, &db, Some(0), true, Some(Step::DeleteLegacyDb)).unwrap();
        assert!(!db.exists() && !data.join(RETIRED_MARKER).exists());
        assert_eq!(startup_check(&data, &db).unwrap(), MarkerState::Retired);
        assert!(data.join(RETIRED_MARKER).exists());
        // ...and the retry of the whole retirement, as a restart that decided to run it again, is also fine.
        retire_legacy_db(&data, &db, Some(0), true).unwrap();
        assert_eq!(startup_check(&data, &db).unwrap(), MarkerState::Retired);

        // Killed after step 3 is the finished state: `Retired`.
        let dir = tempfile::tempdir().unwrap();
        let (data, db) = node(dir.path(), true);
        retire_legacy_db_until(&data, &db, Some(0), true, Some(Step::WriteRetired)).unwrap();
        assert_eq!(startup_check(&data, &db).unwrap(), MarkerState::Retired);
    }

    /// A pending retirement whose `agc_state` has vanished does NOT finish deleting the only remaining copy.
    #[test]
    fn pending_with_agc_state_gone_refuses_and_keeps_the_legacy_db() {
        let dir = tempfile::tempdir().unwrap();
        let (data, db) = node(dir.path(), true);
        retire_legacy_db_until(&data, &db, Some(0), true, Some(Step::WritePending)).unwrap();
        fs::remove_dir_all(agc_state_dir_in(&data)).unwrap();
        let e = startup_check(&data, &db).expect_err("refused");
        assert!(matches!(e, RetirementError::PendingButAgcStateAbsent { .. }), "{e}");
        assert!(e.to_string().contains(PENDING_MARKER), "{e}");
        assert!(db.exists(), "the legacy db is untouched");
        assert!(!data.join(RETIRED_MARKER).exists());
    }

    /// `retired` and a legacy `db` present: REFUSE (restored from a backup, or re-created by a start).
    #[test]
    fn retired_with_a_legacy_db_present_refuses() {
        let dir = tempfile::tempdir().unwrap();
        let (data, db) = node(dir.path(), true);
        retire_legacy_db(&data, &db, Some(0), true).unwrap();
        fs::create_dir_all(&db).unwrap();
        let e = startup_check(&data, &db).expect_err("refused");
        assert!(matches!(e, RetirementError::RetiredButLegacyDbPresent { .. }), "{e}");
        assert!(e.to_string().contains(RETIRED_MARKER), "{e}");
    }

    /// `agc_state` absent and `retired` present: REFUSE, and nothing is created: never a silent restart from genesis.
    #[test]
    fn retired_with_agc_state_absent_refuses_and_creates_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (data, db) = node(dir.path(), true);
        retire_legacy_db(&data, &db, Some(0), true).unwrap();
        fs::remove_dir_all(agc_state_dir_in(&data)).unwrap();
        let e = startup_check(&data, &db).expect_err("refused");
        assert!(matches!(e, RetirementError::RetiredButAgcStateAbsent { .. }), "{e}");
        assert!(e.to_string().contains("NOT starting a new chain from genesis"), "{e}");
        assert!(!agc_state_dir_in(&data).exists() && !db.exists(), "the check creates nothing");
    }

    /// The legacy `db` may live outside `data_dir` (a configured `lmdb_path`): the delete still finds it.
    #[test]
    fn a_legacy_db_outside_data_dir_is_retired_too() {
        let dir = tempfile::tempdir().unwrap();
        let (data, _) = node(dir.path(), true);
        let elsewhere = dir.path().join("elsewhere").join("db");
        fs::create_dir_all(&elsewhere).unwrap();
        fs::write(elsewhere.join("data.mdb"), b"x").unwrap();
        retire_legacy_db(&data, &elsewhere, Some(3), true).unwrap();
        assert!(!elsewhere.exists());
        assert_eq!(startup_check(&data, &elsewhere).unwrap(), MarkerState::Retired);
    }

    #[test]
    fn a_legacy_path_that_contains_the_data_dir_is_refused_and_nothing_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let (data, _) = node(dir.path(), true);
        let err = retire_legacy_db(&data, dir.path(), Some(3), true).unwrap_err();
        assert!(matches!(err, RetirementError::NotReady(_)));
        assert!(agc_state_dir_in(&data).join("data.mdb").exists(), "the AGC chain state is never touched");
        assert!(!data.join(PENDING_MARKER).exists());
    }

    /// A legacy path inside `agc_state` (a misconfigured `lmdb_path`) is refused, directly and via `..`, and nothing is touched.
    #[test]
    fn a_legacy_path_inside_agc_state_is_refused_and_nothing_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let (data, _) = node(dir.path(), true);
        let agc = agc_state_dir_in(&data);
        for legacy in [agc.clone(), agc.join("db"), data.join("db").join("..").join(agc.file_name().unwrap())] {
            let err = retire_legacy_db(&data, &legacy, Some(3), true).unwrap_err();
            assert!(matches!(err, RetirementError::NotReady(_)), "{legacy:?}: {err}");
            assert!(agc.join("data.mdb").exists(), "the AGC chain state is never touched ({legacy:?})");
            assert!(!data.join(PENDING_MARKER).exists());
        }
    }
}
