// Copyright 2026. The AggoraCoin Project
//
// Story 18.15 (D-828): **a testnet build stops on a supply difference.** The feature is `supply-check`; the tests that need it are gated on it, the
// ones that must hold with it OFF are not. Run both ways: `cargo test --release --lib --no-default-features supply_check -- --test-threads=1` and the
// same with `--features supply-check`.
use super::*;

/// The shared honest chain: empty blocks, then payments owing to two cities, then more empty blocks.
fn honest_chain(s: &mut AgcChainState<ModelCheck>) {
    // Enough blocks first that the coinbases the payments spend have matured into the tree (the fold refuses a pool that goes negative).
    extend(s, 4, 10);
    apply_owing(s, &[(1, 5, 100), (2, 5, 250), (3, 9, 7)], 20);
    extend(s, 2, 30);
    apply_owing(s, &[(4, 9, 11), (5, 0, 3)], 21);
    extend(s, 1, 40);
}

/// C0/C7: with or without the feature, this chain has ONE tip hash and ONE note root: the check changes no byte of any block, record or hash. The
/// two figures are pinned; the same test runs in both builds, so equality with the pin is equality between the two.
#[test]
fn supply_check_the_same_chain_has_the_same_tip_and_root_with_and_without_the_feature() {
    let mut s = started(ModelCheck::default());
    honest_chain(&mut s);
    let tip = s.tip().unwrap().unwrap();
    let root = root_now(&s);
    let got = format!("{} {:02x?}", hex::encode(tip.hash.as_slice()), root);
    assert_eq!(tip.height, 9);
    assert_eq!(got, PINNED_TIP_AND_ROOT, "the tip hash and note root of the fixture chain (feature on: {})", cfg!(feature = "supply-check"));
}

// Re-pinned whenever the genesis moves: Story 17.23 (D-829 A7, the manifest gained `launch.nonce`), then Story 17.19 (D-829 A5, a new section 2 row; the
// tip was 0ed39599...9359c6, the root [28, 1f, eb, 62, .., 13, 0a, e3]), then Story 17.16 (D-829 A3, two section 2 values; the tip was
// 338c032e...ebce, the root [2f, c5, da, b9, .., c0, e6, 0e]), then Story 17.24 (D-828, DW-897, the `constant.*` manifest lines; the tip was
// 9e3ae8cf...5b2, the root [10, bc, 9b, bd, .., a8, ba, 84, 3e]).
// Story 1.26 (D-843): re-pinned with the new LocalNet genesis; it was "686b1f1758375bc99ef7b67836d719bf40e2204f972d69fd95d58e8ee06d4e79".
// Story 23.3 (D-844/D-846): re-pinned again (the manifest gained the hybrid rows and the moved constants, so the genesis moved); it was "e18193a0...3ba3" with the root [0b, 4f, .., f3, 08].
// Story 23.4 (D-844): re-pinned again (the Foundation signer is hybrid in the manifest, so the genesis moved); it was "cf0ddfca...4f3e" with the root [05, 61, .., 10, 30].
// Story 23.5 (D-844): re-pinned again (the founder checkpoint keys are hybrid in the manifest, so the genesis moved); it was "fbade830...6bca" with the root [2f, 02, .., fa, fa].
// Story 23.7: re-pinned again (two manifest names and one new line, so the genesis moved); it was "32890bf9...5e38" with the root [05, 16, .., 73, ac].
// Story 24.7a (D-909, P6; re-pinned in P7b): the genesis moved once (the new key digests and the PAIR_* constants in the manifests) and the fixture chain's payments are the
// pair-key encoding, so the tip and the root moved; it was "0365e119...1e4d" with the root [09, b7, .., 26, fe].
// Story 19.3 (D-857 (a)): the genesis moved once with Story 19.2c (the rise cap's constant and the per-height RandomX entry in the manifests), so the tip and the root
// moved (read from the whole-suite run of 2026-12-10); it was "d3f1e857...8a93" with the root [10, 57, .., fe, 22].
// Stories 26.1 to 26.10 (D-919): the genesis id covers what the rules do, so it moved; it was "4febf486...86e4" with the root [03, bc, .., a2, c5]. Checked: with
// the old manifest text put under the same code, the LocalNet genesis is the old one and this chain gives the old pin.
// AIP-0001 and AIP-0002 (the stamp rule and the age of a RandomX key): the genesis moved; it was "57b5c4b4...ba23" with the root [08, ce, .., b7, ae]. Checked: with
// the old input digest put under the new code, this chain gives the old pin.
const PINNED_TIP_AND_ROOT: &str = "6260ccce5d193eb89fe37b236b8a199348b34e39fc7ea95c3538f83a43c3875b [1d, 52, 86, 7b, 98, dd, 08, eb, 93, 7b, 5c, 13, c8, b1, 33, 32, 9e, 47, 71, f9, 0e, a6, 5f, 45, 68, 9b, d2, 1d, de, 55, 62, 23]";

#[test]
fn supply_check_is_off_in_every_default_and_release_feature_set() {
    let manifest = include_str!("../../../../Cargo.toml");
    let default_line = manifest.lines().find(|l| l.trim_start().starts_with("default =")).expect("a default feature line");
    assert!(!default_line.contains("supply-check"), "{default_line}");
    // No other feature of this crate implies it.
    for line in manifest.lines().filter(|l| l.contains(" = [") && !l.trim_start().starts_with("supply-check")) {
        assert!(!line.contains("supply-check"), "a feature implies supply-check: {line}");
    }
    let node = include_str!("../../../../../../applications/agc_node/Cargo.toml");
    let default_line = node.lines().find(|l| l.trim_start().starts_with("default =")).expect("agc_node's default line");
    assert!(!default_line.contains("supply-check"), "{default_line}");
}

#[test]
fn the_supply_check_is_refused_on_mainnet() {
    use super::supply_check::check_feature_network;
    for net in [Network::LocalNet, Network::TestNet] {
        check_feature_network(net).expect("honoured here");
    }
    let mainnet = check_feature_network(Network::MainNet);
    if cfg!(feature = "supply-check") {
        assert!(matches!(mainnet, Err(AgcStateError::SupplyCheckOffNetwork(_))), "{mainnet:?}");
        // and the start-up gate the node calls first thing, before a database opens
        assert!(crate::chain_storage::agc_selector::check_start_network(Network::MainNet).is_err());
    } else {
        mainnet.expect("without the feature nothing is refused");
    }
}

#[cfg(feature = "supply-check")]
mod with_the_feature {
    use super::*;

    #[test]
    fn an_honest_chain_never_trips_the_supply_check() {
        let mut s = started(ModelCheck::default());
        honest_chain(&mut s);
        assert!(s.supply.fold_is_held(), "the whole chain ran in one process from height 1: the full check ran every block");
        assert_eq!(s.bad_blocks().len(), 0);
    }

    #[test]
    fn a_forged_coinbase_amount_stops_the_node_at_that_height() {
        let mut s = started(ModelCheck::default());
        extend(&mut s, 2, 10);
        let b = build(&mut s, Build::new(Vec::new(), 12));
        s.hooks.tamper_supply_coinbase = Some(1);
        let e = s.apply_block(&b).expect_err("a forged coinbase stops the node");
        match &e {
            AgcStateError::SupplyDifference { height: 3, quantity: "coinbase", city: None, re_derived, recorded } => {
                assert_eq!(*recorded, *re_derived + 1);
            },
            other => panic!("{other:?}"),
        }
        assert!(e.to_string().contains("height 3") && e.to_string().contains("coinbase"), "{e}");
        assert!(!e.is_the_blocks_fault(), "never a verdict on the block");
        assert_eq!(s.bad_blocks().len(), 0, "the block is not bad-listed");
        assert_eq!(s.tip().unwrap().unwrap().height, 2, "the block was not kept as the tip");
        // C6: the state is whole; the same honest block, checked again, passes. (The held fold is gone after a stop, so the coinbase is no longer
        // compared until a rewind to genesis: the check's stated limit, RESULTS.md.)
        s.apply_block(&b).expect("the honest block, now unforged, is applied");
        assert_eq!(s.tip().unwrap().unwrap().height, 3);
    }

    #[test]
    fn a_forged_city_counter_stops_the_node_at_that_height() {
        let mut s = started(ModelCheck::default());
        extend(&mut s, 4, 10);
        let root = root_now(&s);
        let b = build(&mut s, Build::new(vec![owing(1, root, 5, 100)], 20));
        s.hooks.tamper_supply_counter = Some((5, 1));
        let e = s.apply_block(&b).expect_err("a forged counter stops the node");
        assert!(
            matches!(e, AgcStateError::SupplyDifference { height: 5, quantity: "city counter", city: Some(5), re_derived: 100, recorded: 101 }),
            "{e:?}"
        );
        assert_eq!(s.bad_blocks().len(), 0);
        assert_eq!(s.tip().unwrap().unwrap().height, 4);
        assert_eq!(counters_of(&s, &[5]), vec![0], "nothing of the block was kept");
        // C6: checked again with the state still wrong, the same named error at the same height.
        s.hooks.tamper_supply_counter = Some((5, 1));
        assert!(matches!(s.apply_block(&b), Err(AgcStateError::SupplyDifference { height: 5, quantity: "city counter", city: Some(5), .. })));
        s.apply_block(&b).expect("unforged, the same block applies");
        assert_eq!(counters_of(&s, &[5]), vec![100]);
    }

    /// A forged `generated_after` is a forged reward: named, with two DIFFERENT figures.
    #[test]
    fn a_forged_generated_total_stops_the_node_with_two_different_figures() {
        let mut s = started(ModelCheck::default());
        extend(&mut s, 2, 10);
        let b = build(&mut s, Build::new(Vec::new(), 12));
        s.hooks.tamper_supply_generated = Some(1);
        match s.apply_block(&b) {
            Err(AgcStateError::SupplyDifference { height: 3, quantity: "reward", re_derived, recorded, .. }) => assert_eq!(recorded, re_derived + 1),
            other => panic!("{other:?}"),
        }
        assert_eq!(s.tip().unwrap().unwrap().height, 2);
        s.apply_block(&b).expect("unforged, the block applies");
    }

    /// A FALL is never read as a rise of 0 (the pure comparisons the check calls).
    #[test]
    fn a_fall_is_a_difference_never_a_rise_of_zero() {
        use super::super::supply_check::{counter_difference, fall_difference};
        assert!(counter_difference(5, 7, 10, 10, 0).is_none() && counter_difference(5, 7, 10, 15, 5).is_none());
        match counter_difference(5, 7, 10, 9, 0) {
            Some(AgcStateError::SupplyDifference { height: 5, quantity: "city counter", city: Some(7), re_derived: 10, recorded: 9 }) => {},
            other => panic!("{other:?}"),
        }
        assert!(matches!(counter_difference(5, 7, 10, 12, 5), Some(AgcStateError::SupplyDifference { re_derived: 5, recorded: 2, .. })));
        assert!(fall_difference(5, "generated total", 100, 100).is_none());
        assert!(matches!(
            fall_difference(5, "generated total", 100, 99),
            Some(AgcStateError::SupplyDifference { quantity: "generated total", re_derived: 100, recorded: 99, .. })
        ));
    }

    /// C5: a rewind drops the held fold (it cannot un-step); the replay and a different branch are checked on what the parent records.
    #[test]
    fn a_reorg_never_trips_the_supply_check_on_an_honest_branch() {
        let mut s = started(ModelCheck::default());
        honest_chain(&mut s);
        s.rewind_to(5).expect("rewind");
        assert!(!s.supply.fold_is_held(), "a rewind drops the fold: never a stale one");
        extend(&mut s, 3, 70);
        apply_owing(&mut s, &[(9, 5, 4)], 80);
        assert_eq!(s.tip().unwrap().unwrap().height, 9);
        // the partial check still catches a forged counter on the new branch
        let root = root_now(&s);
        let b = build(&mut s, Build::new(vec![owing(10, root, 5, 4)], 81));
        s.hooks.tamper_supply_counter = Some((5, 2));
        assert!(matches!(s.apply_block(&b), Err(AgcStateError::SupplyDifference { height: 10, quantity: "city counter", .. })));
    }
}

/// T5: the cost per block, measured (an ignored test; the command is in `testnet/results/story-18-15/RESULTS.md`). The same chain, `BLOCKS` blocks of
/// four payments each after a warm-up, timed over `apply_block` alone (building excluded).
#[test]
#[ignore = "a measurement, not a check"]
fn supply_check_cost_per_block() {
    const BLOCKS: u64 = 300;
    let mut s = started(ModelCheck::default());
    extend(&mut s, 4, 10);
    let mut built = Vec::new();
    for i in 0..BLOCKS {
        let root = root_now(&s);
        let n = 1000 + 4 * i;
        let payments = (0..4).map(|k| owing(n + k, root, (k as u32) % 7, 10)).collect();
        let b = build(&mut s, Build::new(payments, 100 + i));
        let t = std::time::Instant::now();
        s.apply_block(&b).expect("honest");
        built.push(t.elapsed());
    }
    #[cfg(feature = "supply-check")]
    assert!(s.supply.fold_is_held(), "the measured run used the full check, not the partial one");
    let total: std::time::Duration = built.iter().sum();
    println!(
        "COST feature={} blocks={BLOCKS} total_apply_ms={:.1} per_block_us={:.0}",
        cfg!(feature = "supply-check"),
        total.as_secs_f64() * 1e3,
        total.as_secs_f64() * 1e6 / BLOCKS as f64
    );
}
