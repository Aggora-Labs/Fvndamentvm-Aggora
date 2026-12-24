//! Story 28.7: what the problem report (`toolchain/agc-report.sh`) asks of the shipped programs: a version that names the commit, and the genesis id from a
//! node that opens nothing. Both run the real binaries from an empty working directory with an empty HOME.

use std::process::Command;

use tari_common::configuration::Network;

fn run(bin: &str, args: &[&str]) -> String {
    let dir = tempfile::tempdir().unwrap();
    let out = Command::new(bin)
        .args(args)
        .current_dir(dir.path())
        .env("HOME", dir.path())
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .expect("run the program");
    assert!(out.status.success(), "{args:?}: {:?}: {}", out.status, String::from_utf8_lossy(&out.stderr));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "{args:?} created a file");
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

#[test]
fn story_28_7_node_and_miner_versions_name_the_commit() {
    let version = minotari_app_utilities::consts::APP_VERSION;
    assert!(version.matches('-').count() >= 2, "version, commit and profile: {version}");
    assert_eq!(run(env!("CARGO_BIN_EXE_agc_node"), &["--version"]), format!("agc_node {version}"));
    assert_eq!(run(env!("CARGO_BIN_EXE_agc_miner"), &["--version"]), format!("agc_miner {version}"));
}

#[test]
fn story_28_7_the_node_prints_its_genesis_id_and_opens_nothing() {
    for (name, network) in [("testnet", Network::TestNet), ("localnet", Network::LocalNet)] {
        let want: String = tari_core::blocks::genesis_block::agc_genesis_id(network).iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(run(env!("CARGO_BIN_EXE_agc_node"), &["--print-genesis-id", "--network", name]), want);
    }
}
