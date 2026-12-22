//! Story 12.6: the policy "a panic is the task's, not the process's" holds only while unwinding is on and overflow checks
//! stay on in release. A manifest scan, in the style of the repo's other invariant scans, so a later edit cannot turn it off.

fn manifest(rel: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn assignments(toml: &str, key: &str) -> Vec<String> {
    toml.lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .filter(|l| l.split('=').next().map(str::trim) == Some(key))
        .map(|l| l.split('=').nth(1).unwrap_or("").split('#').next().unwrap_or("").trim().trim_matches('"').to_string())
        .collect()
}

#[test]
fn no_profile_of_the_workspace_or_agc_node_aborts_on_panic() {
    for rel in ["Cargo.toml", "../../Cargo.toml"] {
        for value in assignments(&manifest(rel), "panic") {
            assert_ne!(value, "abort", "{rel} sets panic = \"abort\": one panic would end the whole node (Story 12.6)");
        }
    }
}

#[test]
fn release_overflow_checks_stay_on() {
    let ws = manifest("../../Cargo.toml");
    assert_eq!(assignments(&ws, "overflow-checks"), ["true"], "overflow-checks must be set exactly once, to true");
}

/// The wiring is pinned as text, like the manifests: the helper and hook are tested directly, but nothing else would fail if
/// `bootstrap.rs` or `main.rs` went back to the wide bind or to a hook that exits the process.
#[test]
fn the_shipped_binary_uses_the_loopback_default_and_the_returning_hook() {
    let bootstrap = manifest("src/bootstrap.rs");
    assert!(bootstrap.contains("crate::config::http_listen_ip("), "bootstrap.rs must take the HTTP bind from http_listen_ip");
    assert!(!bootstrap.contains("0.0.0.0"), "bootstrap.rs must not name a wide default bind");
    let main = manifest("src/main.rs");
    assert!(main.contains("install_panic_hook()"), "main.rs must install the returning panic hook");
    assert!(!main.contains("set_hook"), "main.rs must not install its own hook");
    assert!(!main.contains("process::exit(500)"), "a panic must not end the process");
}
