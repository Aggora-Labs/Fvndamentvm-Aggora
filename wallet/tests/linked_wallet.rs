//! A wallet file reached through a symbolic link: the link is followed once, so the lock, the save and the files kept beside the wallet are the target's.
//! Run: `cargo test --release --test linked_wallet` (from `wallet/`).
#![cfg(unix)]
use std::io::Write;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use wallet::hash::Hasher;
use wallet::keys::Keys;
use wallet::store::{Kdf, Store, StoreError};

/// A wallet in `dir/kept/`, and a link to it in `dir/home/`.
fn linked(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("agc-link-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("kept")).unwrap();
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let (real, link) = (dir.join("kept/w.agcw"), dir.join("home/wallet.agcw"));
    let mut h = Hasher::new().unwrap();
    let (entropy, keys) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    Store::create(&real, "pw", Kdf::TESTING, &entropy, agc_constants::Network::LocalNet, keys.address(), true).unwrap();
    symlink(&real, &link).unwrap();
    (dir, real, link)
}

fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).unwrap().file_type().is_symlink()
}

fn run(wallet: &Path, args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_agc-wallet"))
        .args(["--wallet", wallet.to_str().unwrap(), "--passphrase-stdin", "--network", "local"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // A command that stops before it reads standard input closes it.
    let _ = child.stdin.as_mut().unwrap().write_all(stdin.as_bytes());
    child.wait_with_output().unwrap()
}

fn said(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

#[test]
fn a_linked_wallet_is_locked_and_saved_at_its_target() {
    let (dir, real, link) = linked("store");
    let mut s = Store::open(&link, "pw").unwrap();
    assert!(matches!(Store::open(&real, "pw"), Err(StoreError::InUse(_))), "the target opens while the link's wallet is open");
    s.set_default_city(3).unwrap();
    assert!(is_link(&link), "a save replaced the link with a file");
    drop(s);
    assert_eq!(Store::open(&real, "pw").unwrap().default_city(), Some(3), "the target holds what was saved through the link");
    // And the other way round.
    let held = Store::open(&real, "pw").unwrap();
    assert!(matches!(Store::open(&link, "pw"), Err(StoreError::InUse(_))));
    drop(held);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_new_wallet_is_never_written_over_a_link() {
    let (dir, real, link) = linked("create");
    let before = std::fs::read(&real).unwrap();
    let mut h = Hasher::new().unwrap();
    let (entropy, keys) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let make = |at: &Path| Store::create(at, "pw", Kdf::TESTING, &entropy, agc_constants::Network::LocalNet, keys.address(), true);
    assert!(matches!(make(&link), Err(StoreError::Exists(_))), "a link to a wallet");
    assert_eq!(std::fs::read(&real).unwrap(), before);
    let dangling = dir.join("home/nothing.agcw");
    symlink(dir.join("kept/not-there.agcw"), &dangling).unwrap();
    assert!(matches!(make(&dangling), Err(StoreError::Exists(_))), "a link to nothing");
    assert!(is_link(&dangling) && !dir.join("kept/not-there.agcw").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_payment_files_of_a_linked_wallet_are_beside_its_target() {
    let (dir, real, link) = linked("outbox");
    let key = Store::open(&real, "pw").unwrap().local_key().unwrap();
    let kept = wallet::route::write_outbox(&dir.join("kept/outbox"), &vec![0u8; wallet::send::wire_size()], &key).unwrap();
    let o = run(&link, &["abandon", kept.to_str().unwrap()], "pw\nabandon\n");
    assert!(o.status.success(), "{}", said(&o));
    assert!(!kept.exists() && dir.join("kept/outbox/abandoned").join(kept.file_name().unwrap()).is_file());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A wallet file that was moved away and linked back leaves its payment files, its archive and its checkpoint record beside the link. Looking only beside the target would
/// miss a payment with no answer, and a second one could be built: the command stops and says so.
#[test]
fn files_left_beside_the_link_stop_the_command() {
    for left in ["outbox/x.agcpay", "outbox/refused/x.agcpay", "archive/x.agcpay", "wallet.agcw.founder"] {
        let (dir, _real, link) = linked("left");
        let at = dir.join("home").join(left);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(&at, b"left here").unwrap();
        let o = run(&link, &["address"], "pw\n");
        let text = said(&o);
        assert!(!o.status.success() && text.contains("is a link to") && text.contains(dir.join("kept").to_str().unwrap()), "{left}: {text}");
        assert_eq!(std::fs::read(&at).unwrap(), b"left here", "nothing was moved");
        std::fs::remove_file(&at).unwrap();
        let o = run(&link, &["address"], "pw\n");
        assert!(o.status.success(), "control, {left} moved away: {}", said(&o));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
