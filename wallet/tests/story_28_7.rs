//! Story 28.7: `agc-wallet --version`, which the problem report reads.

use std::process::Command;

#[test]
fn story_28_7_the_wallet_says_its_version_and_opens_nothing() {
    let dir = std::env::temp_dir().join(format!("agc_wallet_version_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_agc-wallet"))
        .arg("--version")
        .current_dir(&dir)
        .env("HOME", &dir)
        .env_remove("XDG_DATA_HOME")
        .output()
        .expect("run agc-wallet");
    assert!(out.status.success(), "{:?}: {}", out.status, String::from_utf8_lossy(&out.stderr));
    let commit = option_env!("AGC_COMMIT").unwrap_or("unknown");
    assert_eq!(String::from_utf8(out.stdout).unwrap(), format!("agc-wallet {}-{commit}\n", env!("CARGO_PKG_VERSION")));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "--version created a file");
    std::fs::remove_dir_all(&dir).unwrap();
}
