//! Story 12.28 (D-219; V12.17-3, V12.17-4): the unit stops restarting at exactly 101 and 115, no fatal reason can exit with either by
//! accident, the unit does not set `KillMode=process`, and a release binary carries no failpoint symbol.

use std::collections::BTreeSet;

use agc_node::chain_model_fatal_exit;
use tari_common::exit_codes::ExitCode;
use tari_core::chain_storage::chain_model_driver::{FATAL_EXIT_CODE_DEFAULT, FATAL_EXIT_CODE_POISONED};

fn unit() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/deploy/agc_node.service")).expect("the unit file")
}

/// Setting lines only (comments dropped), so a comment cannot satisfy or break a test.
fn settings(unit: &str) -> Vec<(String, String)> {
    unit.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('['))
        .filter_map(|l| l.split_once('=').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())))
        .collect()
}

#[test]
fn the_unit_prevents_restart_only_on_101_and_115_and_no_fatal_reason_uses_them() {
    let s = settings(&unit());
    let prevented: Vec<&String> = s.iter().filter(|(k, _)| k == "RestartPreventExitStatus").map(|(_, v)| v).collect();
    assert_eq!(prevented.len(), 1, "exactly one RestartPreventExitStatus line");
    let codes: BTreeSet<i32> = prevented[0].split_whitespace().map(|c| c.parse().expect("a number")).collect();
    assert_eq!(codes, BTreeSet::from([101, 115]), "the unit stops restarting at exactly 101 and 115");
    assert!(s.iter().any(|(k, v)| k == "Restart" && v == "on-failure"), "and still restarts on other failures");

    // The two codes name the two intended exits...
    assert_eq!(ExitCode::ConfigError as i32, 101);
    assert_eq!(ExitCode::DbInconsistentState as i32, 115);
    assert_eq!(FATAL_EXIT_CODE_POISONED, 115);
    // ...and a chain-model death or stall is restarted (102), not 101 (which is also Rust's own main-thread panic exit).
    assert_eq!(FATAL_EXIT_CODE_DEFAULT, 102);
    assert_eq!(ExitCode::UnknownError as i32, 102);
    // Whatever code a fatal signal carries, the exit it produces is 102 or 115, never 101.
    for code in -1..300 {
        let exit = chain_model_fatal_exit("test", code).exit_code as i32;
        assert!(exit == 102 || exit == 115, "code {code} produced exit {exit}");
    }
}

#[test]
fn unit_has_no_killmode_process() {
    for (k, v) in settings(&unit()) {
        assert_ne!(k, "KillMode", "a stopped `bb` child must die with the unit: KillMode={v}");
    }
}

/// The token that exists only in a build with the `failpoints` feature: the `AGC_FAILPOINT` parser's refusal message. (The point names
/// themselves are compiled into comparisons and are not findable as bytes; measured on a `--features failpoints` build.)
const FAILPOINT_TOKENS: [&[u8]; 1] = [b"AGC_FAILPOINT names no kill point"];

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// **Story 12.28 (V12.17-4).** The binary this test run builds (`agc_node`, release under `--release`) carries no failpoint symbol unless
/// the `failpoints` feature is on; with it on, the same scan FINDS the tokens, so a passing run is not a scan that cannot see.
#[test]
fn release_binary_contains_no_failpoint_symbol() {
    let bytes = std::fs::read(env!("CARGO_BIN_EXE_agc_node")).expect("the agc_node binary");
    for token in FAILPOINT_TOKENS {
        let found = contains(&bytes, token);
        if cfg!(feature = "failpoints") {
            assert!(found, "the scan cannot see {:?} in a failpoints build, so the check proves nothing", String::from_utf8_lossy(token));
        } else {
            assert!(!found, "a build without the `failpoints` feature carries {:?}", String::from_utf8_lossy(token));
        }
    }
}
