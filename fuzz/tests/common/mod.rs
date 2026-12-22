//! Shared by the test binaries: finding the committed inputs and running a target's check without letting a panic escape.
#![allow(dead_code)]
use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    path::{Path, PathBuf},
};

pub fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn read_dir_sorted(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    v.sort();
    v
}

/// Runs `check` on `data`; `Err(message)` if it panicked.
pub fn run(check: fn(&[u8]), data: &[u8]) -> Result<(), String> {
    catch_unwind(AssertUnwindSafe(|| check(data))).map_err(|p| {
        p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "a panic without a message".into())
    })
}

/// The corpus files of `<target>`: the generated seeds and the fuzzer-grown corpus.
pub fn inputs_of(target: &str) -> Vec<PathBuf> {
    let mut v = read_dir_sorted(&crate_dir().join("seeds").join(target));
    v.extend(read_dir_sorted(&crate_dir().join("fuzz").join("corpus").join(target)));
    v
}
