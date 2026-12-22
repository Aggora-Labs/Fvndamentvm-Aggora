//! Story 12.23 (DW-509), rewritten by Story 16.17 (D-814 §5): the flag `--enforce-retired-checkpoints` no longer exists, so the REAL binary exits
//! non-zero on it as an unknown argument and never starts. The environment variable `AGC_NODE_ENFORCE_RETIRED_CHECKPOINTS` is read by nothing, so setting it is silently ignored (deferred, low; the tests here set only the flag).

use std::process::Command;

fn run(configure: impl FnOnce(&mut Command)) -> (bool, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_agc_node"));
    cmd.env_remove("AGC_NODE_ENFORCE_RETIRED_CHECKPOINTS");
    configure(&mut cmd);
    let out = cmd.output().expect("spawn agc_node");
    (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn the_binary_no_longer_knows_enforce_retired_checkpoints() {
    let (ok, stderr) = run(|c| {
        c.arg("--enforce-retired-checkpoints");
    });
    assert!(!ok, "the node started with a flag that no longer exists");
    assert!(stderr.contains("unexpected argument"), "{stderr}");
}

#[test]
fn the_binary_help_lists_no_enforce_retired_checkpoints() {
    let out = Command::new(env!("CARGO_BIN_EXE_agc_node")).arg("--help").output().expect("spawn agc_node");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && !text.contains("enforce-retired-checkpoints"), "{text}");
}
