use agc_constants::{agc_blocks_per_epoch, agc_first_release_depth, Network};

/// Jean's condition (ii): fails if mainnet is not 43,200 (Story 1.25, D-805: 21,600 at 120 s).
#[test]
fn agc_blocks_per_epoch_mainnet_is_43200() {
    assert_eq!(agc_blocks_per_epoch(Network::MainNet), 43_200);
    assert_eq!(agc_blocks_per_epoch(Network::TestNet), 1_440);
    assert_eq!(agc_blocks_per_epoch(Network::LocalNet), 10);
}

/// Jean's condition (i): the dependency list is EMPTY (no [dependencies], [build-dependencies] or [dev-dependencies] entry).
#[test]
fn agc_constants_dependency_list_is_empty() {
    let toml = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
    // The only dependency table allowed is a bare, empty `[dependencies]`; any other header naming "dependencies"
    // (dotted, dev-, build-, target-specific, workspace) is a dependency, and so is any key under the bare one, and so is
    // any dotted KEY naming it (`dev-dependencies.x = ..` or `target.'cfg(unix)'.dependencies.x = ..` before the first header).
    let mut in_deps = false;
    for line in toml.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        if line.starts_with('[') {
            assert!(!line.contains("dependencies") || line == "[dependencies]", "dependency table: {line}");
            in_deps = line == "[dependencies]";
        } else {
            let key = line.split('=').next().unwrap_or(line);
            assert!(!in_deps && !key.contains("dependencies"), "dependency: {line}");
        }
    }
    // And the lockfile, if present, names only this package.
    if let Ok(lock) = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.lock")) {
        assert_eq!(lock.matches("[[package]]").count(), 1, "Cargo.lock lists more than this crate");
    }
}

/// The crate's source holds no `use` of another crate (the manifest test above is the real guard; this catches a `pub use` tunnel).
#[test]
fn agc_constants_source_imports_nothing() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs")).unwrap();
    for l in src.lines().map(str::trim).filter(|l| !l.starts_with("//")) {
        assert!(!l.starts_with("use ") && !l.starts_with("pub use ") && !l.contains("extern crate"), "import: {l}");
    }
}

/// Story 9.12: the first-release depth is 1,440 on mainnet (`MAX_REWIND_DEPTH`, a day at 60 s, pinned in the node; Story 1.25) and shorter elsewhere.
#[test]
fn first_release_depth_per_network() {
    assert_eq!(agc_first_release_depth(Network::MainNet), 1_440);
    assert_eq!(agc_first_release_depth(Network::TestNet), 120);
    assert_eq!(agc_first_release_depth(Network::LocalNet), 3);
}

/// Story 21.35 (D-835): the one definition of the recent-root window, at the value it had in the node (D-18, as moved by Story 1.25).
#[test]
fn the_root_window_length_is_200() {
    assert_eq!(agc_constants::ROOT_WINDOW_LEN, 200, "D-18 as moved by Story 1.25; changing it after genesis is a hard fork");
}

/// Story 16.38: the three networks' first leaves are nonzero and pairwise distinct (the node's own test holds each to its derivation).
#[test]
fn the_network_leaves_are_nonzero_and_distinct() {
    use agc_constants::agc_network_leaf;
    let all = [Network::MainNet, Network::TestNet, Network::LocalNet].map(agc_network_leaf);
    for (i, a) in all.iter().enumerate() {
        assert_ne!(*a, [0u8; 32]);
        // Big-endian compare against the BN254 scalar modulus: a leaf the hasher would refuse must not pass here.
        const R: [u8; 32] = [
            0x30, 0x64, 0x4e, 0x72, 0xe1, 0x31, 0xa0, 0x29, 0xb8, 0x50, 0x45, 0xb6, 0x81, 0x81, 0x58, 0x5d, 0x28, 0x33, 0xe8, 0x48, 0x79,
            0xb9, 0x70, 0x91, 0x43, 0xe1, 0xf5, 0x93, 0xf0, 0x00, 0x00, 0x01,
        ];
        assert!(a[..] < R[..], "a network leaf must be below the BN254 scalar modulus");
        for b in &all[i + 1..] {
            assert_ne!(a, b);
        }
    }
}
