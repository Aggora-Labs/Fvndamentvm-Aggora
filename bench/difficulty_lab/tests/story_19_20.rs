//! Story 19.20 (D-834): the model and the tool, named `story_19_20_`. `cargo +1.95.0 test --release --no-default-features story_19_20_`.
//! The header fixtures are the REPLIES of a public monerod, read 2026-12-06 (`xmr-node.cakewallet.com:18081`, `get_block_header_by_height`):
//! height 3,822,000 (hash 3dab161ece54...589b6f, difficulty 674,683,564,831) and the published genesis block, height 0 (hash 418015bb9ae9...4632e3,
//! difficulty 1, nonce 10000).

mod story_19_20 {
    use agc_difficulty_lab::attack_cost::*;
    use agc_difficulty_lab::retirement::*;
    use agc_difficulty_lab::Constants;

    const REAL: &str = include_str!("fixtures/monero_header_3822000.json");
    const GENESIS: &str = include_str!("fixtures/monero_header_0_genesis.json");

    const FOUND: usize = 2_000_000;

    #[test]
    fn story_19_20_two_branch_model_matches_eyal_sirer_at_the_nine_points() {
        for gamma in [0.0, 0.5, 1.0] {
            for alpha in [0.25, 0.33, 0.40] {
                let t = two_branch(alpha, gamma, FOUND, 1, true);
                let want = eyal_sirer_revenue(alpha, gamma);
                assert!((t.share() - want).abs() < 0.008, "alpha {alpha} gamma {gamma}: simulated {:.4}, closed form {want:.4}", t.share());
                // every block found is canonical or orphaned, bar the private blocks still withheld when the run stops
                let seen = t.selfish_canonical + t.honest_canonical + t.selfish_orphaned + t.honest_orphaned;
                assert!(seen <= FOUND && FOUND - seen < 40, "accounting: {seen} of {FOUND}");
            }
        }
    }

    /// The negative control: remove the strategy (publish at once) and the model must NOT reproduce the selfish figure; remove gamma and it must move.
    #[test]
    fn story_19_20_negative_control_the_honest_baseline_is_refused_by_the_selfish_figure() {
        let honest = two_branch(0.40, 0.5, FOUND, 1, false);
        assert!((honest.share() - 0.40).abs() < 0.004, "honest share {:.4}", honest.share());
        assert_eq!(honest.stale_rate(), 0.0, "an honest pool causes no stale block");
        let want = eyal_sirer_revenue(0.40, 0.5);
        assert!(want - honest.share() > 0.12, "the selfish closed form ({want:.4}) must be far from the honest share ({:.4})", honest.share());
        let g0 = two_branch(0.40, 0.0, FOUND, 1, true).share();
        let g1 = two_branch(0.40, 1.0, FOUND, 1, true).share();
        assert!(g1 - g0 > 0.05, "gamma moves the share: {g0:.4} -> {g1:.4}");
    }

    #[test]
    fn story_19_20_selfish_mining_pays_only_above_the_threshold_and_stales_more_with_size() {
        assert!(two_branch(0.25, 0.0, FOUND, 2, true).share() < 0.25, "below a third at gamma 0 it loses");
        assert!(two_branch(0.40, 0.0, FOUND, 2, true).share() > 0.40, "above a third at gamma 0 it wins");
        assert!(two_branch(0.25, 1.0, FOUND, 2, true).share() > 0.25, "at gamma 1 it wins at 25 %");
        let s = [0.25, 0.33, 0.40].map(|a| two_branch(a, 0.5, FOUND, 3, true).stale_rate());
        assert!(s[0] > 0.0 && s[0] < s[1] && s[1] < s[2], "stale rate grows with the pool: {s:?}");
    }

    #[test]
    fn story_19_20_constants_are_read_from_the_node_and_the_model() {
        let c = Constants::mainnet();
        assert_eq!(c.target_time, 60);
        assert_eq!(c.min_difficulty, 600_000);
        assert_eq!(MAX_REWIND_DEPTH, 1_440);
        assert_eq!(EPOCH_BLOCKS, 43_200);
        let spans = history_spans(&c);
        assert_eq!((spans[0].1, spans[1].1, spans[2].1), (1_440, 10_080, 43_200));
    }

    #[test]
    fn story_19_20_rewrite_cost_is_hand_computed_and_a_minority_cannot_pay_it() {
        // a day at the floor, an attacker twice the honest hashrate: 1,440 x 600,000 x 2 / (2 - 1) = 1.728e9 hashes, in 1,440 x 60 s = 24 h
        let w = rewrite(1_440, 600_000.0, 60, 2.0);
        assert_eq!(w.hashes, 1.728e9);
        assert_eq!(w.hours, 24.0);
        // the reorg at overtaking is n r / (r - 1) = 2,880 blocks, past the 1,440 cap, and the hashes are that many blocks of work
        assert_eq!(w.reorg_depth, 2880.0);
        assert_eq!(w.hashes, w.reorg_depth * 600_000.0);
        assert!(!w.within_cap);
        // a short history by a big attacker stays inside the cap: 100 blocks at r = 10 is 111.1 deep
        assert!(rewrite(100, 6e5, 60, 10.0).within_cap);
        // a far larger attacker approaches n x D from above and never goes below it
        let big = rewrite(1_440, 600_000.0, 60, 1000.0);
        assert!(big.hashes > 1_440.0 * 600_000.0 && big.hashes < 1.002 * 1_440.0 * 600_000.0);
        // the honest hashrate or less: no expected finish, and the chance of catching up is r^n
        let half = rewrite(10, 600_000.0, 60, 0.5);
        assert!(half.hashes.is_infinite());
        assert_eq!(half.success_probability, 0.5f64.powi(10));
        assert!(rewrite(1_440, 6e5, 60, 1.0).hashes.is_infinite());
        // the split past the cap is one block deeper than a day
        let sp = split_past_rewind_cap(6e5, 60, 2.0);
        assert_eq!(sp.reorg_depth, 1_441.0);
        assert_eq!(sp.hashes, 1_441.0 * 6e5, "(cap + 1) blocks of work, whatever the ratio");
        assert_eq!(split_past_rewind_cap(6e5, 60, 10.0).hashes, sp.hashes);
        assert_eq!(sp.hours, 1_441.0 * 60.0 / 2.0 / 3600.0);
        assert!(!sp.within_cap);
        // the cost scales with the difficulty: 10 x the difficulty, 10 x the hashes
        assert_eq!(rewrite(1_440, 6e6, 60, 2.0).hashes, 10.0 * w.hashes);
    }

    #[test]
    fn story_19_20_guards_refuse_nonsense_instead_of_clamping() {
        // a pool cannot hold more of Monero than merge-mines it
        assert!(pool_agc_share(0.25, 0.10).is_err());
        assert!(pool_agc_share(0.05, 0.0).is_err());
        assert!(pool_agc_share(0.05, 1.5).is_err());
        assert!(pool_agc_share(-0.1, 0.5).is_err());
        assert!(pool_agc_share(f64::NAN, 0.5).is_err());
        assert_eq!(pool_agc_share(0.10, 0.10), Ok(1.0));
        assert_eq!(pool_agc_share(0.05, 0.10), Ok(0.5));
        // no division by zero on an empty run
        let t = two_branch(0.3, 0.5, 0, 1, true);
        assert_eq!((t.share(), t.stale_rate(), t.selfish_canonical_per_found()), (0.0, 0.0, 0.0));
        // a zero-block history costs nothing; a zero target is refused
        assert_eq!(rewrite(0, 6e5, 60, 2.0).hashes, 0.0);
        assert!(std::panic::catch_unwind(|| rewrite(10, 6e5, 0, 2.0)).is_err());
    }

    #[test]
    fn story_19_20_inputs_are_the_dated_header() {
        let i = Inputs::dated_2026_12_06();
        assert_eq!(i.monero_difficulty, 674_683_564_831);
        assert!(REAL.contains("\"difficulty\": 674683564831"), "the input is the fixture's difficulty");
        assert!((i.monero_hashrate() - 5.6224e9).abs() < 1e6);
        assert!((i.usd_per_hash() - 1.3344e-10).abs() < 1e-13);
        assert_eq!(pool_agc_share(0.05, 0.10), Ok(0.5));
    }

    // ---- the retirement threshold tool

    /// Hand-computed from the real header (height 3,822,000): D_M = 674,683,564,831; H = floor(D_M / 4) = 168,670,891,207 (4 x 168,670,891,207 =
    /// 674,683,564,828, remainder 3). The hex `wide_difficulty` 0x9d1646331f is the same number.
    #[test]
    fn story_19_20_h_from_the_real_monero_header_by_hand() {
        let t = threshold_from_header(REAL, None, &Constants::mainnet()).expect("a real header is accepted");
        assert_eq!(t.height, 3_822_000);
        assert_eq!(t.hash, "3dab161ece5444ea284b584305d9acc6b2b229e34907eae4211d3859d6589b6f");
        assert_eq!(t.monero_difficulty, 674_683_564_831);
        assert_eq!(t.h, 168_670_891_207);
        assert_eq!(u128::from_str_radix("9d1646331f", 16).unwrap(), 674_683_564_831);
        // the same answer with the tip stated 16 blocks above, as the header's own depth says
        assert_eq!(threshold_from_header(REAL, Some(3_822_016), &Constants::mainnet()).unwrap().h, t.h);
        // it moves with the input by exactly the floor division (4 x 168,670,891,207 = ...828 and 4 x 168,670,891,208 = ...832): ...828 gives
        // the same H, ...827 one less, ...832 one more (hex: 0x9d1646331f is ...831, so ...828 is 0x...1c, ...827 is 0x...1b, ...832 is 0x...20)
        let with = |d: &str, hex: &str| REAL.replace("674683564831,", &format!("{d},")).replace("0x9d1646331f", hex);
        let c = Constants::mainnet();
        assert_eq!(threshold_from_header(&with("674683564828", "0x9d1646331c"), None, &c).unwrap().h, t.h);
        assert_eq!(threshold_from_header(&with("674683564827", "0x9d1646331b"), None, &c).unwrap().h, t.h - 1);
        assert_eq!(threshold_from_header(&with("674683564832", "0x9d16463320"), None, &c).unwrap().h, t.h + 1);
    }

    /// The negative controls: each of these must be refused, and each reason is distinct.
    #[test]
    fn story_19_20_h_refuses_what_section_a3_refuses() {
        let c = Constants::mainnet();
        // the published genesis block (difficulty 1): H would be 0, under the 10 x floor of A.3 item 4
        let e = threshold_from_header(GENESIS, None, &c).unwrap_err();
        assert!(e.contains("10 x min_difficulty"), "{e}");
        // fewer than 10 blocks below the tip
        let e = threshold_from_header(REAL, Some(3_822_005), &c).unwrap_err();
        assert!(e.contains("at least 10"), "{e}");
        // a get_info reply carries `difficulty` but is the NEXT block's: no block_header
        let info = r#"{"result": {"difficulty": 680530480817, "height": 3822017, "wide_difficulty": "0x9e72c70eb1"}}"#;
        assert!(threshold_from_header(info, None, &c).unwrap_err().contains("get_info"));
        // the two difficulty fields disagree
        let bad = REAL.replace("0x9d1646331f", "0x9d1646331e");
        assert!(threshold_from_header(&bad, None, &c).unwrap_err().contains("disagree"));
        // an orphan
        let orphan = REAL.replace("\"orphan_status\": false", "\"orphan_status\": true");
        assert!(threshold_from_header(&orphan, None, &c).unwrap_err().contains("orphan"));
        // item 4: malformed values are refused, never truncated or defaulted
        let d = |from: &str, to: &str| REAL.replace(from, to);
        assert!(threshold_from_header(&d("\"difficulty\": 674683564831", "\"difficulty\": 18446744073709551616"), None, &c).is_err(), "low part above u64");
        let e = threshold_from_header(&d("\"difficulty\": 674683564831", "\"difficulty\": 18446744073709551616"), None, &c).unwrap_err();
        assert!(e.contains("exceeds u64"), "{e}");
        assert!(threshold_from_header(&d("\"difficulty_top64\": 0", "\"difficulty_top64\": 18446744073709551616"), None, &c).unwrap_err().contains("exceeds u64"), "top64 above u64");
        assert!(threshold_from_header(&d("\"difficulty_top64\": 0", "\"difficulty_top64\": x"), None, &c).is_err(), "top64 not a number");
        assert!(threshold_from_header(&d("\"difficulty_top64\": 0,", ""), None, &c).is_err(), "top64 missing");
        assert!(threshold_from_header(&d("0x9d1646331f", "0xzz"), None, &c).is_err(), "wide_difficulty unparseable");
        assert!(threshold_from_header(&d("\"orphan_status\": false,", ""), None, &c).unwrap_err().contains("orphan_status"), "orphan_status missing");
        assert!(threshold_from_header(&d("\"height\": 3822000", "\"height\": 18446744073709551616"), Some(3_822_016), &c).unwrap_err().contains("exceeds u64"), "height above u64");
        assert!(threshold_from_header(&d("\"depth\": 16", "\"depth\": 18446744073709551616"), None, &c).unwrap_err().contains("exceeds u64"), "depth above u64");
        // a difficulty just under the floor margin: 10 x 600,000 x 4 = 24,000,000 is the least D_M that passes
        let ok = REAL.replace("674683564831,", "24000000,").replace("0x9d1646331f", "0x16e3600");
        assert_eq!(threshold_from_header(&ok, None, &c).unwrap().h, 6_000_000);
        let low = REAL.replace("674683564831,", "23999999,").replace("0x9d1646331f", "0x16e35ff");
        assert!(threshold_from_header(&low, None, &c).is_err());
    }
}
