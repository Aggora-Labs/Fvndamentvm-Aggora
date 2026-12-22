//! Story 18.5 (DR-8, K1-K3): **one process holds a wallet store.** The REAL `agc-wallet` binary: a `scan` that is stuck on a node that never answers holds the
//! store, a `status` on the same store is refused by name and writes nothing, killing the scan frees the lock at once, and a different wallet file is never
//! in the way. Run: `cargo test --release --test lock` (from `wallet/`).
//!
//! Rule chosen: EVERY command that opens the store takes the lock, read-only ones (`list`, `address`) too.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use wallet::hash::Hasher;
use wallet::keys::Keys;
use wallet::store::{Kdf, Store, StoreError};

fn wallet_at(dir: &Path, name: &str) -> PathBuf {
    let mut h = Hasher::new().unwrap();
    let (entropy, keys) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let path = dir.join(name);
    Store::create(&path, "pw", Kdf::TESTING, &entropy, agc_constants::Network::LocalNet, keys.address(), true).unwrap();
    path
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agc-lock-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn spawn(path: &Path, args: &[&str]) -> Child {
    let mut c = Command::new(env!("CARGO_BIN_EXE_agc-wallet"))
        .args(["--wallet", path.to_str().unwrap(), "--passphrase-stdin"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.as_mut().unwrap().write_all(b"pw\n").unwrap();
    c
}

fn in_use(path: &Path) -> bool {
    matches!(Store::open(path, "pw"), Err(StoreError::InUse(_)))
}

/// A "node" that accepts a connection and never says a word: the scan that dials it holds the store for as long as it waits.
fn silent_node() -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for s in l.incoming().flatten() {
            held.push(s);
        }
    });
    addr
}

fn wait_until(what: &str, f: impl Fn() -> bool) {
    for _ in 0..300 {
        if f() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("timed out waiting for: {what}");
}

#[test]
fn a_second_process_on_one_store_is_refused_by_name() {
    let d = dir("k1");
    let w = wallet_at(&d, "w.agcw");
    let before = std::fs::read(&w).unwrap();
    let node = silent_node();

    // Negative control: with nothing running the store opens.
    drop(Store::open(&w, "pw").expect("control: a free store opens"));

    let mut scan = spawn(&w, &["scan", "--node", &node, "--network", "local"]);
    wait_until("the scan to hold the store", || in_use(&w));

    // K1: a status beside the scan is refused by name, and writes nothing.
    let o = spawn(&w, &["status", "--node", &node, "--network", "local"]).wait_with_output().unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert!(!o.status.success(), "{text}");
    assert!(text.contains("in use") && text.contains("another wallet command is running") && text.contains(w.to_str().unwrap()), "refused by name: {text}");
    assert_eq!(std::fs::read(&w).unwrap(), before, "the refused command wrote nothing");

    // K3: another wallet file is never in the way.
    let other = wallet_at(&d, "other.agcw");
    drop(Store::open(&other, "pw").expect("a different store opens while the first is held"));

    // K2: killing the first frees the lock at once.
    scan.kill().unwrap();
    scan.wait().unwrap();
    drop(Store::open(&w, "pw").expect("the lock is free once the holder is gone"));
}

#[test]
fn a_read_only_command_is_refused_too_and_a_held_store_in_one_process_refuses_a_second_open() {
    let d = dir("ro");
    let w = wallet_at(&d, "w.agcw");
    let held = Store::open(&w, "pw").unwrap();
    assert!(matches!(Store::open(&w, "pw"), Err(StoreError::InUse(_))));
    let o = spawn(&w, &["address", "--network", "local"]).wait_with_output().unwrap();
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stderr).contains("in use"), "{}", String::from_utf8_lossy(&o.stderr));
    drop(held);
    assert!(spawn(&w, &["address", "--network", "local"]).wait_with_output().unwrap().status.success(), "control: free again");
}
