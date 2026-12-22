//! Story 16.31 review patch: `agc_node --print-constants` must print one JSON object and exit 0
//! WITHOUT opening a database, a log file or a key. The unit test in `print_constants.rs` cannot
//! see `main.rs`'s ordering (the function takes no path), so this one runs the real binary from
//! an empty working directory with an empty HOME and fails if either gains an entry.

use std::process::Command;

#[test]
fn print_constants_runs_the_binary_and_creates_no_file() {
    let base = std::env::temp_dir().join(format!("agc_pc_bin_{}", std::process::id()));
    let (cwd, home) = (base.join("cwd"), base.join("home"));
    std::fs::create_dir_all(&cwd).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_agc_node"))
        .args(["--print-constants", "--network", "localnet"])
        .current_dir(&cwd)
        .env("HOME", &home)
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .expect("run agc_node");
    assert!(out.status.success(), "exit {:?}: {}", out.status, String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.trim_start().starts_with('{') && stdout.trim_end().ends_with('}'), "not one JSON object: {stdout}");
    assert_eq!(std::fs::read_dir(&cwd).unwrap().count(), 0, "the flag created a file in the working directory");
    assert_eq!(std::fs::read_dir(&home).unwrap().count(), 0, "the flag created a file under HOME");
    std::fs::remove_dir_all(&base).unwrap();
}
