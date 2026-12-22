//! Story 14.8 (D-233): the old proof stack (UltraHonk on `bb`, compiled by `nargo`, with its `barretenberg-rs` bindings and the per-payment `bb_pipe` child) is
//! gone from the tree, and this test is what stops it coming back.
//!
//! Two scans over `git ls-files` (so a file is judged by what is tracked, never by what a build left behind):
//!
//! 1. **The word scan.** `barretenberg`, `nargo` and `bb_pipe` (case-insensitive) must not appear in any tracked file outside the ARCHIVE (dated records:
//!    `archive/`, `bench/`, `testnet/results/`, `docs/` prose, `circuits/plonk/results/`) and
//!    outside [`ALLOWED`]: an explicit list, each entry with the reason a mention is not a return. A new file that names them fails here, and adding it to the list is a
//!    decision someone has to write a reason for.
//! 2. **The structural scan**, over EVERY tracked file including the allowed ones: the forms that would be a return of the stack and not a mention of it. A manifest
//!    that depends on a `bb` crate, a process spawned as `bb` or `nargo`, `mod bb_pipe`, a source file named `bb_pipe.rs`, the node reading `AGC_CRS_DIR`, a `Nargo.toml`
//!    under a payment circuit, a `circuits/payment` or `proof-codec` directory. Allowlisting a file never silences this scan.
//!
//! The stack's directories are asserted absent by name as well, so deleting one and quietly recreating it is not a way round.
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("the repository root").to_path_buf()
}

/// The mutation harness runs this crate's tests on a scratch COPY outside the repository; there is no tree to scan there, and the guard has nothing to say about a copy.
fn in_the_repository() -> bool {
    repo().join("plonk-verifier/tests/old_stack_guard.rs").exists() && repo().join(".git").exists()
}

fn tracked() -> Vec<String> {
    let out = Command::new("git").args(["ls-files", "-z"]).current_dir(repo()).output().expect("git ls-files");
    assert!(out.status.success(), "git ls-files failed");
    String::from_utf8(out.stdout).unwrap().split('\0').filter(|f| !f.is_empty()).map(str::to_string).collect()
}

/// Dated records, never edited in place and never read as live (see `AGENTS.md`): a mention in them is history.
const ARCHIVE: &[&str] = &[
    "archive/",
    "bench/",
    "testnet/results/",
    "docs/",
    "circuits/plonk/results/",
];

/// Where the words may still appear, and why. A PREFIX ending in `/` covers a directory; anything else is one file.
const ALLOWED: &[(&str, &str)] = &[
    ("toolchain/README.md", "states that the toolchain was removed"),
    ("toolchain/pins.env", "the comment that says the pins were removed"),
    // Story 14.8 review: one entry PER FILE (a directory entry would let any new file under it name the stack unseen; scan 2 still runs on all of them).
    ("circuits/plonk/README.md", "the circuit's registry says which Noir circuit it replaced and was proved equal to"),
    ("circuits/plonk/REGISTRY.md", "the shared hash and tag registry, carried over from the Noir circuit's README, names where each entry came from"),
    ("circuits/plonk/payment/hash.go", "a comment names the reference instance of Poseidon2 (Barretenberg's BN254 width-4) the constraints implement"),
    ("circuits/plonk/payment/hash_test.go", "a comment names the Noir tests each Go test replaced"),
    ("circuits/plonk/srs/srs.go", "a comment names the Ignition files by the names Barretenberg shipped them under"),
    ("circuits/plonk/testdata/cases.json", "one case note says why `nargo` and gnark encode one input differently (an input-encoding difference, not a circuit one)"),
    ("circuits/plonk/vectors/src/main.rs", "the vector tool's doc and one case note record the Noir oracle the vectors were first checked against"),
    ("circuits/plonk/vectors/src/tests.rs", "a comment cites the Noir known-answer test the vectors were taken from"),
    ("poseidon2/src/lib.rs", "the crate doc names the instance the permutation is (Barretenberg's BN254 width-4 Poseidon2) and where its known answers came from"),
    ("archive/experiments/money-flow/noir/", "a dated record of the Noir spike (Story 4.x measurements); not built, not run, not part of AGC"),
    ("testnet/scripts/agc_live.py", "historical comments in the live harness; the harness runs the wallet's PLONK path"),
    ("node/.cargo/README.md", "the build note says the node no longer needs the old toolchain"),
    ("wallet/src/lib.rs", "the crate doc says the old `nargo`/`bb` path is gone"),
    ("wallet/src/plonk.rs", "the module doc says the old `nargo`/`bb` path and the old wire are gone"),
    ("wallet/src/send.rs", "the module doc says the old `nargo`/`bb` scratch directories went with the old prover"),
];

fn is_archive(f: &str) -> bool {
    ARCHIVE.iter().any(|a| f.starts_with(a))
}

fn is_allowed(f: &str) -> bool {
    ALLOWED.iter().any(|(p, _)| if p.ends_with('/') { f.starts_with(p) } else { f == *p })
}

fn text(f: &str) -> Option<String> {
    std::fs::read_to_string(repo().join(f)).ok()
}

fn lower_contains_any(t: &str, words: &[&str]) -> Option<String> {
    let l = t.to_lowercase();
    words.iter().find(|w| l.contains(*w)).map(|w| (*w).to_string())
}

#[test]
fn no_tracked_file_outside_the_archive_names_the_old_proof_stack_unless_it_is_listed_with_a_reason() {
    if !in_the_repository() {
        return;
    }
    let mut bad = Vec::new();
    for f in tracked() {
        if is_archive(&f) || is_allowed(&f) || f.ends_with("Cargo.lock") || f == "plonk-verifier/tests/old_stack_guard.rs" {
            continue;
        }
        if let Some(t) = text(&f) {
            if let Some(w) = lower_contains_any(&t, &["barretenberg", "nargo", "bb_pipe"]) {
                bad.push(format!("{f}: names `{w}`"));
            }
        }
    }
    assert!(bad.is_empty(), "the old proof stack is back, or a file names it without being listed in ALLOWED with a reason: {bad:#?}");
}

#[test]
fn every_allowed_entry_is_a_real_path_with_a_reason() {
    if !in_the_repository() {
        return;
    }
    let files = tracked();
    for (p, why) in ALLOWED {
        assert!(!why.trim().is_empty(), "{p}: an exemption needs a reason");
        let hit = files.iter().any(|f| if p.ends_with('/') { f.starts_with(p) } else { f == p });
        assert!(hit, "{p} is in ALLOWED but matches no tracked file: remove the stale entry");
    }
}

#[test]
fn nothing_tracked_is_a_return_of_the_old_stack_in_structure_even_in_an_allowed_file() {
    if !in_the_repository() {
        return;
    }
    let mut bad = Vec::new();
    for f in tracked() {
        let name = f.rsplit('/').next().unwrap_or("");
        // Files and directories that ARE the stack.
        if name == "bb_pipe.rs" || name == "toolchain_pins.rs" || name == "Nargo.toml" && !f.starts_with("archive/experiments/money-flow/noir/") && !is_archive(&f) {
            bad.push(format!("{f}: a file of the old stack"));
        }
        if f.starts_with("circuits/payment/") || f.starts_with("proof-codec/") {
            bad.push(format!("{f}: a directory of the old stack"));
        }
        if is_archive(&f) {
            continue;
        }
        let Some(t) = text(&f) else { continue };
        let manifest = name == "Cargo.toml";
        if manifest {
            for dep in ["barretenberg-rs", "agc-proof-codec", "agc-payment-harness", "bb-rs"] {
                if t.lines().any(|l| !l.trim_start().starts_with('#') && l.contains(dep)) {
                    bad.push(format!("{f}: depends on {dep}"));
                }
            }
        }
        let code = f.ends_with(".rs") || f.ends_with(".sh") || f.ends_with(".py") || f.ends_with(".yml") || f.ends_with(".toml") || f.ends_with(".env");
        if !code || f == "plonk-verifier/tests/old_stack_guard.rs" {
            continue;
        }
        for line in t.lines() {
            let l = line.trim_start();
            if l.starts_with("//") || l.starts_with('#') {
                continue; // prose; scan 1 and the allow-list judge it
            }
            for form in ["Command::new(\"bb\")", "Command::new(\"nargo\")", "mod bb_pipe", "use agc_proof_codec", "agc_payment_harness::", "CRS_PATH"] {
                if line.contains(form) {
                    bad.push(format!("{f}: `{form}`"));
                }
            }
        }
        // The node reads no setup directory: its verifier is in-process and the key is compiled in (D-233).
        if f.starts_with("node/") && f.ends_with(".rs") && t.lines().any(|l| !l.trim_start().starts_with("//") && l.contains("AGC_CRS_DIR")) {
            bad.push(format!("{f}: the node reads AGC_CRS_DIR"));
        }
        if f.ends_with(".yml") && (t.contains("noir-lang/noir/releases") || t.contains("AztecProtocol/barretenberg/releases") || t.contains("bb write_vk")) {
            bad.push(format!("{f}: a CI step fetches or runs the old toolchain"));
        }
    }
    assert!(bad.is_empty(), "something of the old proof stack is tracked again: {bad:#?}");
}

#[test]
fn the_old_stacks_directories_and_pins_are_absent() {
    if !in_the_repository() {
        return;
    }
    for gone in ["circuits/payment", "proof-codec", "node/base_layer/core/src/bb_pipe.rs", "node/base_layer/core/src/toolchain_pins.rs", "toolchain/install.sh"] {
        assert!(!repo().join(gone).exists(), "{gone} is back");
    }
    let pins = text("toolchain/pins.env").expect("toolchain/pins.env");
    for removed in ["NARGO_", "BB_VERSION", "BB_URL", "BB_TARBALL", "BB_BIN", "BARRETENBERG_RS", "GRUMPKIN_CRS_SHA256"] {
        assert!(
            !pins.lines().any(|l| !l.trim_start().starts_with('#') && l.starts_with(removed)),
            "toolchain/pins.env pins {removed} again"
        );
    }
}

/// Story 14.8 (spec Intent 6): **no Go in the node's build.** The node verifies in process with `agc-plonk-verifier` (Rust); gnark runs only as the
/// wallet's pinned `agc_prover` and as a test oracle, never in a consensus build. So: no tracked `.go`, `go.mod` or `go.sum` under `node/`; no package
/// in `node/Cargo.lock` that names gnark or a Go binding; no node source or build script that runs `go`; and no node manifest that depends on the Go
/// module's directory (`circuits/plonk`, other than nothing). The lock is checked to hold the verifier and the hash crate, so the test is not vacuous.
#[test]
fn the_nodes_build_has_no_go_and_no_gnark() {
    if !in_the_repository() {
        return;
    }
    let files = tracked();
    let go: Vec<&String> =
        files.iter().filter(|f| f.starts_with("node/") && (f.ends_with(".go") || f.ends_with("/go.mod") || f.ends_with("/go.sum"))).collect();
    assert!(go.is_empty(), "Go source tracked under node/: {go:?}");
    let lock = text("node/Cargo.lock").expect("node/Cargo.lock");
    let names: Vec<&str> = lock.lines().filter_map(|l| l.strip_prefix("name = \"")).map(|n| n.trim_end_matches('"')).collect();
    assert!(names.contains(&"agc-plonk-verifier") && names.contains(&"agc-poseidon2"), "the node's lock holds the Rust verifier and hash");
    let bad: Vec<&&str> = names.iter().filter(|n| n.contains("gnark") || n.contains("cgo") || n.starts_with("go-") || n.starts_with("gobind")).collect();
    assert!(bad.is_empty(), "node/Cargo.lock holds a Go or gnark package: {bad:?}");
    let mut runs_go = Vec::new();
    for f in files.iter().filter(|f| f.starts_with("node/")) {
        let name = f.rsplit('/').next().unwrap_or("");
        let Some(t) = text(f) else { continue };
        if f.ends_with(".rs") {
            for (n, line) in t.lines().enumerate() {
                let code = line.split("//").next().unwrap_or("");
                if code.contains("Command::new(\"go\")") || code.contains("Command::new(\"gofmt\")") {
                    runs_go.push(format!("{f}:{}", n + 1));
                }
            }
        }
        if name == "Cargo.toml" && t.lines().any(|l| !l.trim_start().starts_with('#') && (l.contains("circuits/plonk") || l.contains("gnark"))) {
            runs_go.push(format!("{f}: depends on the Go module or gnark"));
        }
    }
    assert!(runs_go.is_empty(), "the node's build reaches Go: {runs_go:?}");
}
