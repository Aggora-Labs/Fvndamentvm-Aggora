// Copyright 2026. The AggoraCoin Project
//
// Story 19.13b (D-834, AGC-07; package C-5): **a test-only profile of LocalNet whose difficulty is free to move.** LocalNet's `RandomXM` bounds are `min = max = 1`, so until this story no test
// had watched the LWMA run on LocalNet's constants. The profile (`localnet-free-difficulty`, armed by `AGC_LOCALNET_FREE_DIFFICULTY=1`) frees `max` to `u64::MAX` and changes nothing else.
//
// The tests of the constants and the switch (tests 1 to 4) are in `tari_transaction_components` (`consensus_constants.rs`, `story_19_13b_tests`); the profile's genesis manifest (test 5) is
// `agc_block/genesis_manifest_tests.rs`. Here: the start gate (6), a build without the feature (7), the manifests (8), the LWMA on the profile (9) and the database refusal (10).
//
// No test here sets a process variable around a GENESIS: the genesis a process builds is a function of its environment and is cached once, so a test that wants the profile's genesis builds the manifest from a
// constants vector (`Inputs::for_network_with`) and derives the id from its digest (`genesis_block::derivations_for_digest`). The start-gate test (6) does set the variable, around `check_start_network` only (it builds no genesis), under `--test-threads=1` with a restore guard.
//
//   cd node && cargo test --release -p tari_core --lib -- --test-threads=1 story_19_13b_
//   cd node && cargo test --release -p tari_core --features localnet-free-difficulty,test-list7 --lib -- --test-threads=1 story_19_13b_
use tari_transaction_components::consensus::ConsensusConstants;

use super::*;
use crate::chain_storage::{agc_selector::check_start_network, free_difficulty::check_free_difficulty_network};

/// `rules` over exactly the entries of `entries` (what a node's manager is built from).
fn rules_from(entries: Vec<ConsensusConstants>) -> BaseNodeConsensusManager {
    let mut b = BaseNodeConsensusManager::builder(NET);
    for c in entries {
        b = b.add_consensus_constants(c);
    }
    b.build().expect("a LocalNet schedule builds")
}

/// The target every block owes on a chain of `n` blocks stamped `spacing` seconds apart above the genesis, over `entries`' constants. A chain index of records only (no block, no proof of
/// work: raising the minimum would drag RandomX into a unit test), the pattern of `seeded_state`; each target is the LWMA's own (`target_for`), recorded as the block's target and
/// adjusted target, so the next window reads it. Index 0 is height 1.
fn targets_on(entries: Vec<ConsensusConstants>, n: u64, spacing: u64) -> Vec<u64> {
    let mut s: AgcChainState<ModelCheck> =
        AgcChainState::open_with(NET, rules_from(entries), Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx()).expect("open");
    s.apply_genesis().expect("genesis");
    let genesis = s.record(0).unwrap().unwrap();
    let mut accumulated = genesis.accumulated_difficulty;
    let mut out = Vec::new();
    for h in 1..=n {
        let owed = s.target_for(h - 1, h - 1, &[]).expect("the LWMA's target");
        assert_eq!(owed.base, owed.adjusted, "AGC has no backoff");
        let target = owed.adjusted.as_u64();
        out.push(target);
        accumulated += u128::from(target);
        let record = ChainRecord {
            hash: [h as u8; 32],
            timestamp: genesis.timestamp + h * spacing,
            target_difficulty: target,
            adjusted_target: target,
            generated_after: 0,
            accumulated_difficulty: accumulated,
            block_bytes: 1_000,
            coinbase: None,
            seed: None,
            seed_first_seen: false,
            first_index: 0,
            leaf_count: 0,
            public_notes: Vec::new(),
            two_input_spent: 0,
        };
        s.write_record(h, &record).expect("record");
        s.commit_unaligned_for_fixture().expect("the fixture's commit");
        s.tip = Some(Tip { height: h, hash: FixedHash::from([h as u8; 32]) });
    }
    out
}

/// Would catch: the default LocalNet's difficulty moving (the shipped constants changed, or a default build reading the switch): on the same script the default target stays 1 at every height.
/// Both builds.
#[test]
fn story_19_13b_the_default_localnet_difficulty_stays_one_on_the_script_that_moves_the_profile() {
    let targets = targets_on(ConsensusConstants::localnet_with_switch(None), 100, 1);
    assert_eq!(targets.len(), 100);
    assert!(targets.iter().all(|t| *t == 1), "the default LocalNet's target is 1 at every height: {targets:?}");
}

/// Would catch: a profile whose LWMA never leaves the floor (the maximum still 1, or the window ignoring the bounds), a target that FALLS while blocks are fast, or the default LocalNet moving
/// on the same script. The first place the LWMA runs on LocalNet's constants. Blocks one second apart against a 60 s target: the target must rise above 1 and never fall.
#[cfg(feature = "localnet-free-difficulty")]
#[test]
fn story_19_13b_the_lwma_raises_the_target_above_one_on_a_profile_chain_and_the_default_does_not() {
    let targets = targets_on(ConsensusConstants::localnet_free_difficulty(), 100, 1);
    assert_eq!(targets.len(), 100);
    assert_eq!(targets[0], 1, "the first block owes the genesis target, the minimum");
    assert!(targets[99] >= 2, "the target at height 100 is above the floor: {}", targets[99]);
    for w in targets.windows(2) {
        assert!(w[1] >= w[0], "blocks a second apart never lower the target: {targets:?}");
    }
    assert!(targets[2..].iter().all(|t| *t >= 2), "after the first window rows the target is above 1: {targets:?}");
    // The default constants on the same script stay at 1 (the other test, run here as well so one filter shows the pair).
    assert!(targets_on(ConsensusConstants::localnet_with_switch(None), 100, 1).iter().all(|t| *t == 1));
}

/// Would catch: a start gate that lets the free-difficulty build run on MainNet or TestNet, that skips the check when the variable is unset, that accepts a value other than `1` on LocalNet, or a
/// gate that is not wired into `check_start_network` (the selector's refusal must come before any database opens).
#[test]
fn story_19_13b_the_start_gate_refuses_every_network_but_localnet_before_a_database_opens() {
    // Without the feature the rule is a no-op for every network and every value (the variable is never read).
    for n in [Network::MainNet, Network::TestNet, Network::LocalNet] {
        for v in [None, Some("1"), Some("0"), Some("garbage")] {
            assert_eq!(check_free_difficulty_network(false, n, v), Ok(()), "{n:?} {v:?}");
        }
    }
    // With it: MainNet and TestNet refuse even with no variable (the build is refused), naming LocalNet.
    for n in [Network::MainNet, Network::TestNet] {
        for v in [None, Some("1")] {
            let e = check_free_difficulty_network(true, n, v).expect_err("a free-difficulty build refuses a shipped network");
            assert!(e.contains("LocalNet"), "{e}");
        }
    }
    #[cfg(feature = "localnet-free-difficulty")]
    {
        assert_eq!(check_free_difficulty_network(true, Network::LocalNet, None), Ok(()));
        assert_eq!(check_free_difficulty_network(true, Network::LocalNet, Some("1")), Ok(()));
        for bad in ["0", "", "true", "1 ", "2"] {
            let e = check_free_difficulty_network(true, Network::LocalNet, Some(bad)).expect_err(bad);
            assert!(e.contains("AGC_LOCALNET_FREE_DIFFICULTY"), "{bad:?}: {e}");
        }
        // End to end through the selector: the two shipped networks are refused by name, LocalNet with the variable unset starts.
        use crate::chain_storage::agc_selector::ChainModelError;
        for n in [Network::MainNet, Network::TestNet] {
            match check_start_network(n) {
                Err(ChainModelError::FreeDifficulty(m)) => {
                    assert!(m.contains(crate::chain_storage::free_difficulty::FREE_DIFFICULTY_MARKER) && m.contains("LocalNet alone"), "{m}")
                },
                // A build with `test-list7` too (the CI step's flags) meets that feature's refusal first (its gate is earlier in `check_start_network`): still a refusal before a
                // database opens; the free-difficulty rule itself is shown by the pure function above.
                #[cfg(feature = "test-list7")]
                Err(ChainModelError::TestList7(_)) => {},
                other => panic!("{n:?}: {other:?}"),
            }
        }
        // The variable is read by the gate on LocalNet (a mistyped value must refuse, `1` must start): the process environment is shared, this suite runs with `--test-threads=1`
        // and the guard restores the variable on every exit.
        const VAR: &str = "AGC_LOCALNET_FREE_DIFFICULTY";
        struct Restore(Option<std::ffi::OsString>);
        impl Drop for Restore {
            fn drop(&mut self) {
                // SAFETY: single-threaded test run (`--test-threads=1`).
                unsafe {
                    match &self.0 {
                        Some(v) => std::env::set_var(VAR, v),
                        None => std::env::remove_var(VAR),
                    }
                }
            }
        }
        let _restore = Restore(std::env::var_os(VAR));
        // SAFETY: as above.
        unsafe { std::env::remove_var(VAR) };
        check_start_network(Network::LocalNet).expect("LocalNet with the variable unset starts as the default LocalNet");
        unsafe { std::env::set_var(VAR, "1") };
        check_start_network(Network::LocalNet).expect("LocalNet with the variable at 1 starts as the profile");
        for bad in ["0", "true", "1 ", "2"] {
            unsafe { std::env::set_var(VAR, bad) };
            match check_start_network(Network::LocalNet) {
                Err(ChainModelError::FreeDifficulty(m)) => assert!(m.contains(VAR), "{bad:?}: {m}"),
                other => panic!("{bad:?} on LocalNet must be refused by the gate: {other:?}"),
            }
        }
    }
}

/// The lines of `text` (a source file) at which a token is used, outside a comment, with no feature gate on it or just before it.
#[cfg(not(feature = "localnet-free-difficulty"))]
fn ungated_uses(text: &str, tokens: &[&str], window: usize, gate: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut bad = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let code = line.trim_start();
        if code.starts_with("//") || !tokens.iter().any(|t| line.contains(t)) {
            continue;
        }
        let from = i.saturating_sub(window);
        if !lines[from..=i].iter().any(|l| l.contains(gate)) {
            bad.push(format!("line {}: {}", i + 1, line.trim()));
        }
    }
    bad
}

/// Would catch: a default build that reads the variable, builds the profile, or carries the marker: its constants are the default's whatever the value offered, its gate never looks at the value, and
/// every use of the marker and of the variable's name in the three source files sits under the feature's `cfg`. (Default build only.)
#[cfg(not(feature = "localnet-free-difficulty"))]
#[test]
fn story_19_13b_a_build_without_the_feature_never_reads_the_variable_and_never_names_the_marker() {
    assert_eq!(ConsensusConstants::localnet_with_switch(Some("1")), ConsensusConstants::localnet_with_switch(None));
    assert_eq!(check_free_difficulty_network(false, Network::LocalNet, Some("garbage")), Ok(()), "the variable is never read");
    check_start_network(Network::LocalNet).expect("a default build starts on LocalNet");
    const GATE: &str = "#[cfg(feature = \"localnet-free-difficulty\")]";
    let free = include_str!("../../free_difficulty.rs");
    assert!(ungated_uses(free, &["FREE_DIFFICULTY_MARKER", "AGC-LOCALNET-FREE-DIFFICULTY"], 3, GATE).is_empty(), "free_difficulty.rs");
    assert!(free.contains("pub const FREE_DIFFICULTY_MARKER"), "the marker is defined where the scan looks");
    let selector = include_str!("../../agc_selector.rs");
    // The test module of the selector comes last and names nothing of this feature; the warning that names the marker is inside a gated block (the attribute is within ten lines).
    assert!(ungated_uses(selector, &["FREE_DIFFICULTY_MARKER", "free_difficulty_env()"], 10, GATE).is_empty(), "agc_selector.rs");
    let constants = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../transaction_components/src/consensus/consensus_constants.rs"));
    let production = &constants[..constants.find("mod story_19_13b_tests").expect("the test module")];
    assert!(
        ungated_uses(production, &["FREE_DIFFICULTY_ENV", "AGC_LOCALNET_FREE_DIFFICULTY", "std::env::var(Self::FREE"], 10, GATE).is_empty(),
        "consensus_constants.rs"
    );
}

/// The `[features]` section of a manifest, comments dropped, one `(name, rest)` per line.
fn feature_lines(manifest: &str) -> Vec<(String, String)> {
    let section = manifest.split("[features]").nth(1).expect("[features]").split("\n[").next().unwrap();
    section
        .lines()
        .filter(|l| !l.trim_start().starts_with('#') && l.contains('='))
        .map(|l| {
            let (name, rest) = l.split_once('=').unwrap();
            (name.trim().to_string(), rest.to_string())
        })
        .collect()
}

/// Would catch: the feature turned on by default (`default = [...]`), through another feature's list, by the workspace manifest, or by the fuzz or wallet manifest; or defined twice or not at all.
#[test]
fn story_19_13b_no_manifest_turns_the_feature_on_by_default_or_through_another_feature() {
    const F: &str = "localnet-free-difficulty";
    let root = env!("CARGO_MANIFEST_DIR");
    let manifests = [
        ("tari_core", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"))),
        ("tari_transaction_components", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../transaction_components/Cargo.toml"))),
        ("agc_node", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../applications/agc_node/Cargo.toml"))),
    ];
    for (name, text) in manifests {
        let features = feature_lines(text);
        let own: Vec<_> = features.iter().filter(|(n, _)| n == F).collect();
        assert_eq!(own.len(), 1, "{name}: the feature is defined exactly once");
        for (n, rest) in &features {
            if n == F {
                continue;
            }
            assert!(!rest.contains(F), "{name}: feature {n} turns {F} on");
        }
        for (n, rest) in &features {
            if n == "default" {
                assert!(!rest.contains(F), "{name}: the default set names {F}");
            }
        }
        // The name is on exactly one non-comment line of the whole manifest (its own definition): no dependency entry, no other table names it.
        let named = text.lines().filter(|l| !l.trim_start().starts_with('#') && l.contains(F)).count();
        assert_eq!(named, 1, "{name}: {F} is named on {named} non-comment lines, not one");
    }
    // The three links are the forwards and nothing else: each crate's feature enables the next crate's and its own list is that one entry.
    let own = |text: &str| feature_lines(text).into_iter().find(|(n, _)| n == F).unwrap().1;
    assert!(own(manifests[0].1).contains("\"tari_transaction_components/localnet-free-difficulty\""));
    assert!(own(manifests[2].1).contains("\"tari_core/localnet-free-difficulty\""));
    // The workspace manifest and the two crates outside the node workspace never name it.
    for rel in ["../../Cargo.toml", "../../../fuzz/Cargo.toml", "../../../wallet/Cargo.toml"] {
        let text = std::fs::read_to_string(std::path::Path::new(root).join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"));
        assert!(!text.contains(F), "{rel} names {F}");
    }
}

/// Would catch: a profile database opened by a default build (or the reverse): the store's genesis hash is compared with the process's own `G` at open, so a chain written under the profile's
/// manifest is refused by a process that carries another one. The profile's `G` is derived from a manifest built from its constants (no process variable is set); the store's genesis record
/// is rewritten to it, which is what a store written by a profile process holds. Feature build only.
#[cfg(feature = "localnet-free-difficulty")]
#[test]
fn story_19_13b_a_profile_database_is_refused_by_a_default_build_and_the_other_way() {
    use crate::blocks::{genesis_block, genesis_manifest::Inputs};
    let default_entry = ConsensusConstants::localnet_with_switch(None).remove(0);
    let profile_entry = ConsensusConstants::localnet_free_difficulty().remove(0);
    let default_digest = Inputs::for_network_with(NET, &default_entry).digest();
    let profile_digest = Inputs::for_network_with(NET, &profile_entry).digest();
    assert_ne!(default_digest, profile_digest, "the profile's manifest differs");
    let g_default = genesis_block::derivations_for_digest(NET, &default_digest).3;
    let g_profile = genesis_block::derivations_for_digest(NET, &profile_digest).3;
    assert_ne!(g_default, g_profile, "the profile has its own genesis");
    if std::env::var(ConsensusConstants::free_difficulty_env()).is_ok() {
        return; // a process that has the variable set is a misuse of this test (its own G is the profile's)
    }
    assert_eq!(genesis_block::agc_genesis_id(NET), g_default, "this process is a default LocalNet");
    // A store written by a profile process: its genesis record holds the profile's G.
    let dir = tempfile::tempdir().unwrap();
    {
        let mut s = AgcChainState::<ModelCheck>::open_with(
            NET,
            rules(),
            Box::new(LmdbAtomicStore::open(dir.path(), LMDBConfig::default()).unwrap()),
            ModelCheck::default(),
            randomx(),
        )
        .unwrap();
        s.apply_genesis().unwrap();
        let mut record = s.record(0).unwrap().unwrap();
        record.hash = g_profile;
        s.write_record(0, &record).unwrap();
        s.commit_unaligned_for_fixture().unwrap();
    }
    let e = AgcChainState::<ModelCheck>::open_with(
        NET,
        rules(),
        Box::new(LmdbAtomicStore::open(dir.path(), LMDBConfig::default()).unwrap()),
        ModelCheck::default(),
        randomx(),
    );
    match e {
        Err(AgcStateError::GenesisMismatch { network: Network::LocalNet, expected, found }) => {
            assert_eq!(expected, hex::encode(g_default));
            assert_eq!(found, hex::encode(g_profile));
        },
        other => panic!("a default build must refuse a profile store: {:?}", other.err()),
    }
    // The refusal is symmetric: the check compares the store's genesis with the process's own `G`, so a profile process (whose `G` is `g_profile`) meeting a default store (`g_default`) fails the same
    // comparison; the two ids above differ, which is all that comparison reads.
}
