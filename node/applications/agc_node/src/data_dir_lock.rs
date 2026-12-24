// Copyright 2026. The AggoraCoin Project
//
//! **DW-1072: one process at a time holds a node's data directory.** The node, and the offline repair command, take an exclusive lock on
//! `<data_dir>/agc_node.lock` before anything under the directory is opened, and are refused by name when another process holds it. Without it, a second
//! node, or `--repair-agc-state` beside a node that is still running (a stuck node is alive by design), opened the same chain state.
//!
//! The lock is the operating system's (`std::fs::File::try_lock`), so it goes with the process that held it, however that process ended: a killed node
//! leaves the FILE behind and no lock, and nobody has to delete anything. The file says who holds it, for the person who reads the refusal; that text is
//! never what decides.
use std::{
    fs::{File, OpenOptions, TryLockError},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

/// The lock's file, directly in the data directory (not in `agc_state` or `agc_blocks`, which the resync procedure deletes).
pub const LOCK_FILE: &str = "agc_node.lock";

/// The held lock. It is released when this value is dropped, or when the process ends.
#[derive(Debug)]
pub struct DataDirLock {
    _file: File,
}

#[derive(Debug, thiserror::Error)]
pub enum LockError {
    #[error(
        "another agc_node process{} is using the data directory {}: stop it first (one process at a time may open a node's data, the repair command included)",
        holder.map(|p| format!(" (pid {p})")).unwrap_or_default(),
        dir.display()
    )]
    Held { dir: PathBuf, holder: Option<u32> },
    #[error("the lock file {} could not be used: {why}", path.display())]
    Io { path: PathBuf, why: String },
}

/// Takes the lock of `data_dir`, making the directory if this is the first start. It never waits.
pub fn take(data_dir: &Path) -> Result<DataDirLock, LockError> {
    let path = data_dir.join(LOCK_FILE);
    let io = |e: std::io::Error| LockError::Io { path: path.clone(), why: e.to_string() };
    std::fs::create_dir_all(data_dir).map_err(io)?;
    // Never truncated before the lock is held: the text in it may be the holder's.
    let mut file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&path).map_err(io)?;
    match file.try_lock() {
        Ok(()) => {},
        Err(TryLockError::WouldBlock) => {
            let mut text = String::new();
            let holder = (&file).take(32).read_to_string(&mut text).ok().and_then(|_| text.trim().parse().ok());
            return Err(LockError::Held { dir: data_dir.to_path_buf(), holder });
        },
        Err(TryLockError::Error(e)) => return Err(io(e)),
    }
    let wrote = file.set_len(0).and_then(|()| file.seek(SeekFrom::Start(0))).and_then(|_| writeln!(file, "{}", std::process::id()));
    wrote.map_err(io)?;
    Ok(DataDirLock { _file: file })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dw_1072_a_second_holder_of_a_data_directory_is_refused_by_name_and_let_in_once_the_first_is_gone() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("localnet").join("data");
        let first = take(&dir).expect("the first start makes the directory and takes the lock");
        let refused = take(&dir).expect_err("a second holder is refused");
        assert!(matches!(&refused, LockError::Held { holder, .. } if *holder == Some(std::process::id())), "{refused:?}");
        let text = refused.to_string();
        assert!(text.contains(&dir.display().to_string()) && text.contains("stop it first") && text.contains(&format!("pid {}", std::process::id())), "{text}");
        // Another directory is another node's.
        take(&root.path().join("other")).expect("the lock is per data directory");
        drop(first);
        take(&dir).expect("released with its holder");
    }

    /// What a killed node leaves is a file and no lock: the next start is not refused by it, whatever it says.
    #[test]
    fn dw_1072_a_lock_file_left_behind_refuses_nobody() {
        for left in ["", "4194304\n", "not a number, and longer than any process id could ever be written"] {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join(LOCK_FILE), left).unwrap();
            let held = take(dir.path()).expect("nobody holds it");
            assert_eq!(std::fs::read_to_string(dir.path().join(LOCK_FILE)).unwrap(), format!("{}\n", std::process::id()));
            drop(held);
        }
    }

    /// The node takes the lock before the repair command and before the identity: the order in `main.rs` is the fix, so it is held here.
    #[test]
    fn dw_1072_the_node_takes_the_lock_before_it_repairs_or_opens_anything() {
        let main = include_str!("main.rs");
        let at = |what: &str| main.find(what).unwrap_or_else(|| panic!("main.rs no longer has `{what}`"));
        let lock = at("data_dir_lock::take(&config.base_node.data_dir)");
        assert!(lock < at("run_repair_command("), "before the repair command opens the store");
        assert!(lock < at("setup_node_identity(\n"), "before the identity is written");
        assert!(lock < at("run_base_node_with_cli(node_identity"), "before the node opens its stores");
    }
}
