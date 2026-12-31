// Story 7.4a (D-214 section 4, D-215 item 5): the genesis block commits to the manifest's digest, so `G` differs whenever any
// frozen parameter differs. These tests build blocks, so they live under `agc_block/` (the reachability scan's allowed directory);
// the manifest itself is `blocks/genesis_manifest.rs`, which names no AGC type.
// Nothing here records a final hash: the pins are provisional until Story 7.4b stamps the genesis.

use sha2::Digest as _;
use tari_common::configuration::Network;
use tari_common_types::types::FixedHash;

use super::*;
use crate::blocks::{
    genesis_block::{agc_genesis_id, get_agc_genesis_block},
    genesis_manifest::{self, Inputs, DIGEST_LEN, NETWORKS},
};

fn g_with_digest(network: Network, digest: &[u8; DIGEST_LEN]) -> FixedHash {
    let mut block = get_agc_genesis_block(network);
    let text_len = block.header.pow.pow_data.len() - DIGEST_LEN;
    let text = block.header.pow.pow_data[..text_len].to_vec();
    block.header.pow.pow_data = tari_transaction_components::tari_proof_of_work::PowData::from_bytes_truncate(&genesis_manifest::carry(&text, digest));
    block.hash_for_network(network)
}

#[test]
fn the_genesis_carries_the_digest_of_its_manifest_and_nothing_else_moved() {
    for network in NETWORKS {
        let block = get_agc_genesis_block(network);
        let pow = &block.header.pow.pow_data;
        assert_eq!(genesis_manifest::carried_digest(pow), Some(genesis_manifest::inputs_digest(network)), "{network:?}");
        // The digest is the sha256 of the text the committed file holds.
        let file = std::fs::read(format!(
            "{}/../../../genesis/MANIFEST.{}.inputs",
            env!("CARGO_MANIFEST_DIR"),
            genesis_manifest::network_name(network)
        ))
        .expect("the committed inputs file");
        let digest: [u8; 32] = sha2::Sha256::digest(&file).into();
        assert_eq!(genesis_manifest::carried_digest(pow), Some(digest), "{network:?}: the carried digest is the committed text's sha256");
        // No header field, no codec change: the block still round-trips through its wire bytes, to the same hash.
        let back = AgcBlock::from_bytes(&block.to_bytes().expect("encode")).expect("decode");
        assert_eq!(back.hash_for_network(network), block.hash_for_network(network));
        assert_eq!(block.hash_for_network(network).as_slice(), agc_genesis_id(network));
    }
}

/// Given any one manifest input changed, `G` of that network differs; two unchanged builds give one hash; the networks differ.
#[test]
fn changing_any_single_input_changes_the_genesis_hash() {
    let mut all = Vec::new();
    for network in NETWORKS {
        let baseline = get_agc_genesis_block(network).hash_for_network(network);
        assert_eq!(baseline, get_agc_genesis_block(network).hash_for_network(network), "{network:?}: two builds, one hash");
        // The test's own rebuild at the committed digest is the baseline: the helper changes nothing else.
        assert_eq!(g_with_digest(network, &genesis_manifest::inputs_digest(network)), baseline);
        let inputs = Inputs::for_network(network);
        let names = inputs.names();
        assert!(names.len() >= 60, "the manifest must hold every input ({} lines)", names.len());
        let mut moved = std::collections::BTreeSet::new();
        for name in &names {
            let mut flipped = inputs.clone();
            let old = flipped.get(name).expect("value").to_string();
            // Flip the value by one character: the last character becomes a different one.
            let mut new = old.clone();
            let last = new.pop().unwrap_or('0');
            new.push(if last == '0' { '1' } else { '0' });
            flipped.set(name, &new);
            assert_ne!(flipped.digest(), inputs.digest(), "{network:?}: the digest did not move for input `{name}`");
            let g = g_with_digest(network, &flipped.digest());
            assert_ne!(g, baseline, "{network:?}: changing input `{name}` did not change G");
            assert!(moved.insert(g), "{network:?}: two different inputs gave one G");
        }
        all.push(baseline);
    }
    assert_ne!(all[0], all[1], "mainnet and testnet G");
    assert_ne!(all[0], all[2], "mainnet and localnet G");
    assert_ne!(all[1], all[2], "testnet and localnet G");
}

/// Story 17.24 (C3, DW-897): two manifests that differ in one carried consensus constant give two geneses. The six constants are the ones the
/// story names; each is flipped in a test-only manifest, and the genesis (its first leaf and note root re-derived) is rebuilt from that digest.
#[test]
fn story_17_24_a_moved_constant_line_moves_the_digest_and_the_genesis_id() {
    use crate::blocks::genesis_block::derivations_for_digest;
    const LINES: [&str; 6] = [
        "constant.ROOT_WINDOW_LEN",
        "constant.difficulty_block_window",
        "constant.min_difficulty",
        "constant.max_randomx_seed_height",
        "constant.future_time_limit",
        "constant.MAX_MONERO_COINBASE_PREFIX_SIZE",
    ];
    for network in NETWORKS {
        let inputs = Inputs::for_network(network);
        let (_, _, _, g) = derivations_for_digest(network, &inputs.digest());
        assert_eq!(g, agc_genesis_id(network), "{network:?}: at the committed inputs the test construction IS the production genesis");
        let mut seen = std::collections::BTreeSet::from([g]);
        for line in LINES {
            let old: u64 = inputs.get(line).unwrap_or_else(|| panic!("{network:?}: no input `{line}`")).parse().expect("a number");
            // One less at the maximum (LocalNet's seed age is `u64::MAX`), one more everywhere else.
            let new = old.checked_add(1).unwrap_or_else(|| old - 1);
            let mut moved = inputs.clone();
            moved.set(line, &new.to_string());
            assert_ne!(moved.digest(), inputs.digest(), "{network:?}: `{line}` did not move the digest");
            let (_, _, _, other) = derivations_for_digest(network, &moved.digest());
            assert!(seen.insert(other), "{network:?}: moving `{line}` did not give a genesis id of its own");
        }
    }
}

/// Story 17.23 (N5, N6): two launches with different nonces differ in the manifest digest, `G0`, `G`, the first leaf, the genesis note root, the
/// D-212 chain prefix of every tag the chain signs, and a sample award's signed digest; and no two (network, nonce) pairs agree on any of them.
#[test]
fn launch_nonce_two_launches_share_no_identity_across_a_relaunch_or_across_networks() {
    use crate::chain_storage::{
        awards::{AwardDigest, AWARD_DIGEST_TAG, CANCEL_DIGEST_TAG},
        chain_binding::prefixed_hasher,
    };
    use crate::blocks::genesis_block::derivations_for_digest;
    use sha2::Sha256;
    let nonces = [1u64, 2u64];
    let mut seen: Vec<(String, Vec<[u8; 32]>)> = Vec::new();
    for network in NETWORKS {
        for nonce in nonces {
            let mut inputs = Inputs::for_network(network);
            inputs.set("launch.nonce", &nonce.to_string());
            let digest = inputs.digest();
            let (g0, leaf, root, g) = derivations_for_digest(network, &digest);
            // At the compiled nonce, the test construction IS the production genesis (the helper changes nothing else).
            if nonce == tari_transaction_components::consensus::ConsensusConstants::agc_launch_nonce(network) {
                assert_eq!(g, agc_genesis_id(network), "{network:?}");
                assert_eq!(g0, crate::blocks::genesis_block::pre_leaf_genesis_id(network), "{network:?}");
                assert_eq!(leaf, crate::blocks::genesis_block::network_leaf(network), "{network:?}");
                assert_eq!(root, crate::blocks::genesis_block::genesis_note_root(network), "{network:?}");
            }
            let mut ids = vec![digest, g0, g, leaf, root];
            // The chain prefix P(tag) for the tags the chain signs, and a sample award digest (all bound to G).
            for tag in [AWARD_DIGEST_TAG, CANCEL_DIGEST_TAG, crate::consensus::checkpoints::CHECKPOINT_DOMAIN] {
                let mut h: Sha256 = prefixed_hasher(tag, &g);
                h.update(b"sample");
                ids.push(phase1_math::chain_prefix(tag, &g)[32..64].try_into().expect("32 bytes: G"));
                ids.push(h.finalize().into());
            }
            let terms = phase1_math::AwardTerms { code: [0x30; 32], city: 1000, total: 5_000_000_000, schedule: vec![10_000], commitment: [0x40; 32], expiry_epoch: 6 };
            ids.push(terms.digest(&g));
            seen.push((format!("{network:?} nonce {nonce}"), ids));
        }
    }
    for (i, (na, a)) in seen.iter().enumerate() {
        for (nb, b) in &seen[i + 1..] {
            for (k, (x, y)) in a.iter().zip(b).enumerate() {
                assert_ne!(x, y, "{na} and {nb} share identity item {k}");
            }
        }
    }
}

// ---- Story 17.25 (D-828): the anchor check of genesis/build.sh (step 5b) --------------------------------------------------------------

/// What step 5b reads: the genesis timestamp and the not-before text (`pow_data` without the carried digest), from the BUILT genesis.
fn anchor_input(network: Network) -> Vec<u8> {
    let block = get_agc_genesis_block(network);
    let pow = &block.header.pow.pow_data;
    let mut out = format!("timestamp = {}\n", block.header.timestamp.as_u64()).into_bytes();
    out.extend_from_slice(&pow[..pow.len() - DIGEST_LEN]);
    out
}

/// `genesis/build.sh --anchor-check`: `(passed, stdout, stderr)`.
fn run_anchor_check(network: &str, file: &std::path::Path) -> (bool, String, String) {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../genesis/build.sh");
    let out = std::process::Command::new("bash")
        .arg(script)
        .args(["--anchor-check", network])
        .arg(file)
        .output()
        .expect("bash runs genesis/build.sh");
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (out.status.success(), text(&out.stdout), text(&out.stderr))
}

/// The extraction step 5b runs: with `AGC_GENESIS_ANCHOR_WRITE=<dir>` it writes `<dir>/<network>.txt`. Unset, it holds what it would write.
#[test]
fn genesis_anchor_inputs_are_extracted_from_the_built_genesis() {
    let write_to = std::env::var("AGC_GENESIS_ANCHOR_WRITE").ok();
    for network in NETWORKS {
        let input = anchor_input(network);
        let text = String::from_utf8(input.clone()).expect("the not-before text is text");
        assert!(text.lines().nth(1).is_some_and(|l| l.starts_with("AggoraCoin")), "{network:?}: {text}");
        if let Some(dir) = &write_to {
            std::fs::create_dir_all(dir).expect("scratch dir");
            std::fs::write(format!("{dir}/{}.txt", genesis_manifest::network_name(network)), input).expect("write");
        }
    }
}

/// A1-A5: the check against fixtures (beside this file, in `anchor_fixtures/`, never in `genesis/`), and against today's three geneses.
#[test]
fn genesis_anchor_check() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/blocks/agc_block/anchor_fixtures");
    // `Ok` = the build passes, with this in what it prints; `Err` = it FAILS, with this in what it says.
    let cases: [(&str, Result<&str, &str>); 15] = [
        ("equal", Ok("anchor check passed for fixture: the genesis timestamp is +0 s")),
        ("stamp_3600_after", Ok("anchor check passed for fixture: the genesis timestamp is +3600 s")),
        ("stamp_3600_before_offset", Ok("anchor check passed for fixture: the genesis timestamp is -3600 s")),
        // A `-hh:mm` offset with non-zero minutes: read with the wrong sign the instant moves 7 hours, to 28,800 s from the stamp.
        ("stamp_3600_after_negative_offset", Ok("anchor check passed for fixture: the genesis timestamp is +3600 s")),
        ("stamp_3601_after", Err("is +3601 s from the NOT-BEFORE instant")),
        ("stamp_3601_before", Err("is -3601 s from the NOT-BEFORE instant")),
        ("malformed_instant", Err("malformed NOT-BEFORE instant")),
        ("impossible_date", Err("malformed NOT-BEFORE instant")),
        ("none", Ok("anchor check skipped for fixture: no NOT-BEFORE line in the not-before text (B1)")),
        ("lookalike_mid_line", Err("looks like an anchor but is not one")),
        ("lookalike_indented_lower_case", Err("looks like an anchor but is not one")),
        ("lookalike_no_colon", Err("looks like an anchor but is not one")),
        ("lookalike_mid_line_date", Err("looks like an anchor but is not one")),
        ("two_anchors", Err("2 NOT-BEFORE lines")),
        ("empty_text", Err("followed by a not-before text")),
    ];
    for (name, expect) in cases {
        let file = fixtures.join(format!("{name}.txt"));
        assert!(file.is_file(), "{name}: the fixture is missing");
        let (passed, out, err) = run_anchor_check("fixture", &file);
        match expect {
            Ok(says) => assert!(passed && out.contains(says), "{name}: passed {passed}, out {out:?}, err {err:?}"),
            Err(says) => assert!(
                !passed && err.contains("genesis/build.sh: FAIL: anchor check for fixture") && err.contains(says),
                "{name}: passed {passed}, out {out:?}, err {err:?}"
            ),
        }
    }
    // A5: today's texts carry no anchor line, so the three geneses are skipped by name and pass. The expectation is read from each text:
    // the launch step that adds a line (B1) turns the check on, and this test (which step 4 of the build runs) must not fail on that.
    let dir = tempfile::tempdir().unwrap();
    for network in NETWORKS {
        let name = genesis_manifest::network_name(network);
        let file = dir.path().join(format!("{name}.txt"));
        std::fs::write(&file, anchor_input(network)).unwrap();
        let (passed, out, err) = run_anchor_check(name, &file);
        assert!(passed, "{name}: {err}");
        if String::from_utf8(anchor_input(network)).unwrap().lines().any(|l| l.starts_with("NOT-BEFORE:")) {
            assert!(out.starts_with(&format!("anchor check passed for {name}: ")), "{name}: {out:?}");
        } else {
            assert_eq!(out.trim_end(), format!("anchor check skipped for {name}: no NOT-BEFORE line in the not-before text (B1)"));
        }
    }
    // Step 5b's loop, as the full build calls it: one network over the limit, in any position, or a missing file, fails the step.
    let step = |bad: Option<(&str, Option<&str>)>| {
        let dir = tempfile::tempdir().unwrap();
        for network in NETWORKS {
            let name = genesis_manifest::network_name(network);
            let fixture = match bad {
                Some((n, f)) if n == name => f,
                _ => Some("equal"),
            };
            if let Some(f) = fixture {
                std::fs::copy(fixtures.join(format!("{f}.txt")), dir.path().join(format!("{name}.txt"))).unwrap();
            }
        }
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../genesis/build.sh");
        std::process::Command::new("bash")
            .arg(script)
            .arg("--anchor-step")
            .arg(dir.path())
            .output()
            .expect("bash runs genesis/build.sh")
    };
    let good = step(None);
    assert!(good.status.success(), "three good files pass the step");
    for network in NETWORKS {
        let name = genesis_manifest::network_name(network);
        assert!(!step(Some((name, Some("stamp_3601_after")))).status.success(), "{name} over the limit must fail the step");
        assert!(!step(Some((name, None))).status.success(), "{name} missing must fail the step");
    }
    // The outer call's last look at step 5b's log: every network needs a verdict. The log is what the step above really printed, so the
    // step's wording and the guard's pattern cannot drift apart unseen.
    let printed = String::from_utf8(good.stdout).unwrap();
    let verdicts = |without: &[&str]| {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("anchor.txt");
        let mut text = String::from("== 5b. the anchor check\n");
        for line in printed.lines() {
            if !without.iter().any(|name| line.contains(&format!(" for {name}: "))) {
                text.push_str(line);
                text.push('\n');
            }
        }
        std::fs::write(&log, text).unwrap();
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../genesis/build.sh");
        let out = std::process::Command::new("bash")
            .arg(script)
            .arg("--anchor-verdicts")
            .arg(&log)
            .output()
            .expect("bash runs genesis/build.sh");
        (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let (passed, err) = verdicts(&[]);
    assert!(passed, "a log with every verdict passes: {printed:?} {err:?}");
    // A skip is a verdict too (today's three geneses print one each).
    let skipped: String =
        ["mainnet", "testnet", "localnet"].map(|n| format!("   anchor check skipped for {n}: no line\n")).concat();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("anchor.txt"), skipped).unwrap();
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../genesis/build.sh");
    let out = std::process::Command::new("bash")
        .arg(script)
        .arg("--anchor-verdicts")
        .arg(dir.path().join("anchor.txt"))
        .output()
        .expect("bash runs genesis/build.sh");
    assert!(out.status.success(), "three skips pass: {}", String::from_utf8_lossy(&out.stderr));
    let all: Vec<&str> = NETWORKS.into_iter().map(genesis_manifest::network_name).collect();
    let (passed, err) = verdicts(&all);
    assert!(!passed && err.contains("step 5b gave no anchor verdict for "), "a log with the header alone must fail by name: {err:?}");
    for name in &all {
        let (passed, err) = verdicts(&[*name]);
        assert!(
            !passed && err.contains(&format!("step 5b gave no anchor verdict for {name}")),
            "a log with no verdict for {name} must fail by name: {err:?}"
        );
    }
}

/// The accessor the node's `stale` alert is given is the built genesis's own stamp.
#[test]
fn genesis_anchor_check_the_alert_accessor_is_the_built_genesis_stamp() {
    for network in NETWORKS {
        let stamp = get_agc_genesis_block(network).header.timestamp.as_u64();
        assert_eq!(crate::blocks::genesis_block::agc_genesis_timestamp(network), stamp, "{network:?}");
    }
}

/// ⭐ **Story 19.13b (D-834): the free-difficulty profile has its OWN genesis, and the default LocalNet's is the committed one.** Would catch: a default build whose LocalNet manifest is not
/// `genesis/MANIFEST.localnet.inputs` (a constant moved by the profile's plumbing; the committed-manifest test above is the oracle and is re-run beside this one), and a profile whose genesis is the
/// default's (a profile node and a default node would then accept each other's chain). In a feature build the profile's inputs differ from the committed ones in exactly the two lines that read the
/// bounds (`constant.proof_of_work` and `constant.max_difficulty`: the spec said one line, but the manifest carries the bound twice, once in the map's line and once as its own constant) and the digests differ.
/// The inputs are built from a constants vector (`Inputs::for_network_with`), so no process variable is set.
#[test]
fn story_19_13b_the_profile_has_its_own_genesis_and_the_default_genesis_is_the_committed_one() {
    use tari_transaction_components::consensus::ConsensusConstants;
    let committed = std::fs::read_to_string(format!("{}/../../../genesis/MANIFEST.localnet.inputs", env!("CARGO_MANIFEST_DIR"))).expect("the committed LocalNet inputs");
    let default = Inputs::for_network_with(Network::LocalNet, &ConsensusConstants::localnet_with_switch(None)[0]);
    assert_eq!(default.render(), committed, "the default LocalNet's manifest is the committed one, byte for byte");
    assert_eq!(default.digest(), sha2::Sha256::digest(committed.as_bytes()).as_slice(), "and so is its digest");
    #[cfg(feature = "localnet-free-difficulty")]
    {
        let profile = Inputs::for_network_with(Network::LocalNet, &ConsensusConstants::localnet_free_difficulty()[0]);
        assert_ne!(profile.digest(), default.digest(), "the profile's genesis input differs");
        assert_eq!(profile.names(), default.names(), "the same lines");
        let moved: Vec<String> = profile.names().into_iter().filter(|n| profile.get(n) != default.get(n)).collect();
        assert_eq!(moved, vec!["constant.max_difficulty".to_string(), "constant.proof_of_work".to_string()], "only the lines that read the bounds differ");
        assert_eq!(profile.get("constant.min_difficulty"), Some("1"));
        assert_eq!(profile.get("constant.max_difficulty"), Some(u64::MAX.to_string().as_str()));
        assert_eq!(profile.get("constant.proof_of_work"), Some(format!("RandomXM{{max_difficulty={},min_difficulty=1,target_time=60}}", u64::MAX).as_str()));
        // And the genesis id built from each digest differs.
        let g = |d: &[u8; DIGEST_LEN]| crate::blocks::genesis_block::derivations_for_digest(Network::LocalNet, d).3;
        assert_ne!(g(&profile.digest()), g(&default.digest()));
    }
}

// ---- Story 1.28 (D-919, D-921 item 2): the freeze gate of genesis/build.sh ------------------------------------------------------------
// The gate reads the COMPILED constants (the manifest has no line for the founder key, and a new line would move every `G`). A test writes one report per
// network; `genesis/build.sh --freeze-check` judges it (Python, `-I`). This is TEST CODE ONLY: no production file, manifest line or constant moves.
// The recogniser knows the public labels this repository makes its placeholders from. A random 32-byte string nobody holds is NOT recognised: the gate
// is a tripwire, never proof that a key is held (Story 23.8's signature check and Story 23.9's rehearsal prove that).

const FREEZE_FOUNDATION_LABEL: &[u8] = b"AGC/v1/placeholder-foundation-slh";
const FREEZE_FOUNDER_LABEL: &[u8] = b"AGC/v1/placeholder-founder-slh";
const FREEZE_CITY_LABEL: &[u8] = b"AGC/v1/placeholder-city-slh";

/// `SHA-256(label ‖ network byte)`: the construction of the Foundation's and the founder's placeholder halves.
fn freeze_network_label_hash(label: &[u8], network: Network) -> [u8; 32] {
    sha2::Sha256::new().chain_update(label).chain_update([network.as_byte()]).finalize().into()
}

/// `SHA-256("AGC/v1/placeholder-city-slh" ‖ i as u32 LE)`: row `i` of the placeholder city table.
fn freeze_city_label_hash(row: usize) -> [u8; 32] {
    sha2::Sha256::new().chain_update(FREEZE_CITY_LABEL).chain_update((row as u32).to_le_bytes()).finalize().into()
}

/// Every Foundation or founder placeholder half of any network (a founder key holding another network's placeholder is still a placeholder).
fn freeze_authority_placeholders() -> Vec<[u8; 32]> {
    NETWORKS
        .into_iter()
        .flat_map(|n| [freeze_network_label_hash(FREEZE_FOUNDATION_LABEL, n), freeze_network_label_hash(FREEZE_FOUNDER_LABEL, n)])
        .collect()
}

/// `all-zero`, `placeholder` (one of `known`) or `not-a-known-placeholder`.
fn freeze_classify(half: &[u8], known: &[[u8; 32]]) -> &'static str {
    if half.iter().all(|b| *b == 0) {
        "all-zero"
    } else if known.iter().any(|k| k.as_slice() == half) {
        "placeholder"
    } else {
        "not-a-known-placeholder"
    }
}

/// The report the judge reads: `name = value` lines. Pure: the keys and the two manifest labels are arguments.
fn freeze_report_from(
    network: Network,
    foundation_keys: &[[u8; 64]],
    founder_keys: &[[u8; 64]],
    city_rows: &[[u8; 64]],
    foundation_label: &str,
    city_label: &str,
) -> String {
    assert!(!foundation_label.contains('\n') && !city_label.contains('\n'), "a label is one line");
    let known = freeze_authority_placeholders();
    let slh = |key: &[u8; 64]| *phase1_math::key_halves(key).1;
    let mut out = format!("network = {}\n", genesis_manifest::network_name(network));
    out.push_str(&format!("foundation.signer.count = {}\n", foundation_keys.len()));
    for (i, key) in foundation_keys.iter().enumerate() {
        out.push_str(&format!("foundation.signer.{i}.slh_half = {}\n", freeze_classify(&slh(key), &known)));
    }
    out.push_str(&format!("foundation.signer.status_label = {foundation_label}\n"));
    out.push_str(&format!("founder.count = {}\n", founder_keys.len()));
    for (i, key) in founder_keys.iter().enumerate() {
        out.push_str(&format!("founder.{i}.slh_half = {}\n", freeze_classify(&slh(key), &known)));
    }
    let (mut placeholder, mut zero) = (0usize, 0usize);
    for (i, row) in city_rows.iter().enumerate() {
        match freeze_classify(&slh(row), &[freeze_city_label_hash(i)]) {
            "placeholder" => placeholder += 1,
            "all-zero" => zero += 1,
            _ => {}
        }
    }
    out.push_str(&format!("city.rows = {}\ncity.rows_placeholder = {placeholder}\ncity.rows_all_zero = {zero}\n", city_rows.len()));
    out.push_str(&format!("city.status_label = {city_label}\n"));
    out
}

/// The report of `network`'s compiled constants: its genesis signer, its founder keys, the city key table it uses and the two manifest labels.
fn freeze_report_for_network(network: Network) -> String {
    use crate::chain_storage::{city_keys::CityKeySet, foundation::genesis_signer_key};
    use tari_transaction_components::consensus::ConsensusConstants;
    let inputs = Inputs::for_network(network);
    let rows: Vec<[u8; 64]> = CityKeySet::frozen_for(network).expect("the city key table parses").iter().copied().collect();
    freeze_report_from(
        network,
        &[genesis_signer_key(network)],
        ConsensusConstants::founder_checkpoint_keys(network),
        &rows,
        inputs.get("foundation.signer_status").expect("the Foundation signer's status line"),
        inputs.get("artifact.city_keys.status").expect("the city keys' status line"),
    )
}

const FREEZE_SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../genesis/build.sh");

/// `genesis/build.sh <args>` with the build's own process variables removed (these tests also run inside the inner build, which sets them).
fn run_freeze_script(args: &[&str]) -> std::process::Output {
    std::process::Command::new("bash")
        .arg(FREEZE_SCRIPT)
        .args(args)
        .env_remove("AGC_GENESIS_INNER")
        .env_remove("AGC_SKIP_PLONK")
        .env_remove("AGC_GENESIS_OUTER_PID")
        .output()
        .expect("bash runs genesis/build.sh")
}

fn freeze_fixture_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/blocks/agc_block/freeze_fixtures")
}

fn freeze_fixture(name: &str) -> String {
    std::fs::read_to_string(freeze_fixture_dir().join(format!("{name}.txt"))).unwrap_or_else(|e| panic!("{name}: the fixture is missing: {e}"))
}

/// `--freeze-check <network> <file>` over `text`: `(exit code, stdout, stderr)`.
fn freeze_check_text(network: &str, text: &str) -> (i32, String, String) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("report.txt");
    std::fs::write(&file, text).unwrap();
    let out = run_freeze_script(&["--freeze-check", network, file.to_str().unwrap()]);
    (out.status.code().expect("not killed"), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

/// The extraction step 5c and `--freeze-gate` run: with `AGC_GENESIS_FREEZE_WRITE=<dir>` it writes `<dir>/<network>.txt`; unset, it checks the shape.
#[test]
fn story_1_28_the_extraction_writes_one_file_per_network() {
    let write_to = std::env::var("AGC_GENESIS_FREEZE_WRITE").ok();
    for network in NETWORKS {
        let name = genesis_manifest::network_name(network);
        let report = freeze_report_for_network(network);
        assert!(report.starts_with(&format!("network = {name}\n")), "{name}: {report}");
        for key in [
            "foundation.signer.count",
            "foundation.signer.0.slh_half",
            "foundation.signer.status_label",
            "founder.count",
            "city.rows",
            "city.rows_placeholder",
            "city.rows_all_zero",
            "city.status_label",
        ] {
            assert!(report.lines().any(|l| l.starts_with(&format!("{key} = "))), "{name}: no `{key}` line in {report}");
        }
        assert_eq!(report.lines().filter(|l| l.starts_with("founder.") && l.contains(".slh_half = ")).count(), if name == "localnet" { 0 } else { 1 }, "{name}");
        if let Some(dir) = &write_to {
            std::fs::create_dir_all(dir).expect("scratch dir");
            std::fs::write(format!("{dir}/{name}.txt"), report).expect("write");
        }
    }
}

/// G1-G10, G18: the judge against its fixtures. Each refusal names its fault; `real_keys` is clean; LocalNet is exempt by network, never by content.
#[test]
fn story_1_28_the_gate_refuses_each_placeholder_by_name_and_passes_a_real_key_fixture() {
    // (fixture, network, `Ok` = exit 0 with this on stdout / `Err` = exit code and every one of these on stderr)
    let cases: [(&str, &str, Result<&str, (i32, Vec<&str>)>); 16] = [
        ("real_keys", "mainnet", Ok("freeze gate for mainnet: clean")),
        ("real_keys", "localnet", Ok("freeze gate for localnet: not applicable")),
        ("foundation_placeholder", "mainnet", Err((1, vec!["Foundation signer 0", "the placeholder", "Story 23.8"]))),
        ("founder_placeholder", "mainnet", Err((1, vec!["founder checkpoint key 0", "the placeholder", "Story 23.8"]))),
        ("city_table_placeholder", "mainnet", Err((1, vec!["city key table: 28414 of 28414 rows", "Story 23.9"]))),
        ("city_one_placeholder_row", "mainnet", Err((1, vec!["1 of 28414 rows"]))),
        ("city_label_placeholder", "mainnet", Err((1, vec!["manifest is stale", "re-render with genesis/render.sh"]))),
        ("city_label_lies", "mainnet", Err((1, vec!["28414 of 28414 rows", "label and the table disagree"]))),
        ("city_label_testnet_held", "testnet", Ok("freeze gate for testnet: clean")),
        ("foundation_label_placeholder", "mainnet", Err((1, vec!["Foundation signer's manifest label still says PLACEHOLDER", "manifest is stale"]))),
        ("all_placeholder", "mainnet", Err((1, vec!["Foundation signer 0", "founder checkpoint key 0", "city key table: 28414 of 28414 rows"]))),
        ("all_placeholder", "localnet", Ok("freeze gate for localnet: not applicable")),
        ("founder_all_zero", "mainnet", Err((1, vec!["founder checkpoint key 0", "all zero"]))),
        ("missing_line", "mainnet", Err((2, vec!["missing line `city.rows_all_zero`"]))),
        ("malformed_line", "mainnet", Err((2, vec!["malformed line", "founder.0.slh_half placeholder"]))),
        ("no_founder_key", "mainnet", Err((2, vec!["no founder checkpoint key"]))),
    ];
    for (fixture, network, expect) in cases {
        let (code, out, err) = freeze_check_text(network, &freeze_fixture(fixture));
        match expect {
            Ok(says) => assert!(code == 0 && out.contains(says) && err.is_empty(), "{fixture}/{network}: code {code}, out {out:?}, err {err:?}"),
            Err((want, says)) => {
                assert!(code == want && out.is_empty(), "{fixture}/{network}: code {code} (want {want}), out {out:?}, err {err:?}");
                for s in says {
                    assert!(err.contains(&format!("genesis/build.sh: FAIL: freeze gate for {network}: ")) && err.contains(s), "{fixture}/{network}: `{s}` not in {err:?}");
                }
            }
        }
    }
    // The empty file is refused (fail closed), whatever the network.
    let (code, out, err) = freeze_check_text("mainnet", &freeze_fixture("empty"));
    assert!(code == 2 && out.is_empty() && err.contains("is empty"), "empty: {code} {out:?} {err:?}");
    // A missing file is refused too.
    let out = run_freeze_script(&["--freeze-check", "mainnet", "/nonexistent/freeze-report.txt"]);
    assert_eq!(out.status.code(), Some(2), "a missing report is refused");
    // A report for another network is refused (a TestNet report cannot pass for MainNet).
    let (code, _, err) = freeze_check_text("mainnet", &freeze_fixture("city_label_testnet_held"));
    assert!(code == 2 && err.contains("the report is for 'testnet'"), "{code} {err:?}");
    // The TestNet city line names Story 6.7 (it shares MainNet's placeholder table today); MainNet's names Story 23.9.
    let on_testnet = freeze_fixture("city_table_placeholder").replace("network = mainnet", "network = testnet");
    let (code, _, err) = freeze_check_text("testnet", &on_testnet);
    assert!(code == 1 && err.contains("Story 6.7"), "{code} {err:?}");
    // G18: Story 6.7's TESTNET-HELD label over a placeholder row is a lie and is refused.
    let lie = freeze_fixture("city_label_testnet_held").replace("city.rows_placeholder = 0", "city.rows_placeholder = 28414");
    let (code, _, err) = freeze_check_text("testnet", &lie);
    assert!(code == 1 && err.contains("28414 of 28414 rows") && err.contains("label and the table disagree"), "{code} {err:?}");
    // An unknown word, a count that is not a number and an unknown line are refused, never read as clean.
    for (from, to, says) in [
        ("founder.0.slh_half = not-a-known-placeholder", "founder.0.slh_half = real", "unknown word"),
        ("city.rows = 28414", "city.rows = lots", "is not a count"),
        ("city.rows_all_zero = 0", "city.rows_all_zero = 0\nsomething.else = 1", "unknown line"),
        ("city.rows_placeholder = 0", "city.rows_placeholder = 28415", "exceed city.rows"),
    ] {
        let (code, out, err) = freeze_check_text("mainnet", &freeze_fixture("real_keys").replace(from, to));
        assert!(code == 2 && out.is_empty() && err.contains(says), "{from}: {code} {out:?} {err:?}");
    }
}

/// G13: the recogniser against the code. For MainNet and TestNet it says `placeholder` for the Foundation signer's, the founder's and the city rows' SLH-DSA
/// halves exactly where the manifest's label says PLACEHOLDER, and what it says is a recomputed label hash: a drift in the construction of any of the three
/// (a renamed label, another byte) turns the answer into `not-a-known-placeholder` while the label still says PLACEHOLDER, and this test fails. Before and
/// after Stories 23.8 and 23.9: when a half is real, the label must stop saying PLACEHOLDER.
#[test]
fn story_1_28_the_recogniser_sees_every_placeholder_the_code_holds_and_agrees_with_the_manifest_labels() {
    use crate::chain_storage::{city_keys::CityKeySet, foundation};
    use tari_transaction_components::consensus::ConsensusConstants;
    // The copies of the labels equal the code's: the Foundation's placeholder function is public.
    for network in NETWORKS {
        assert_eq!(freeze_network_label_hash(FREEZE_FOUNDATION_LABEL, network), foundation::placeholder_slh_half(network), "{network:?}: the Foundation label copy");
    }
    for network in [Network::MainNet, Network::TestNet] {
        let name = genesis_manifest::network_name(network);
        let inputs = Inputs::for_network(network);
        let report = freeze_report_for_network(network);
        let line = |key: &str| report.lines().find_map(|l| l.strip_prefix(&format!("{key} = "))).unwrap_or_else(|| panic!("{name}: no `{key}`")).to_string();
        // The Foundation signer: the answer is "placeholder" exactly where the manifest's status line says PLACEHOLDER.
        let signer_is_placeholder = line("foundation.signer.0.slh_half") == "placeholder";
        assert_eq!(signer_is_placeholder, inputs.get("foundation.signer_status").unwrap().contains("PLACEHOLDER"), "{name}: Foundation: recogniser vs label");
        if signer_is_placeholder {
            assert_eq!(foundation::genesis_signer_key(network)[32..], foundation::placeholder_slh_half(network), "{name}: the half IS the recomputed label hash");
        }
        // The founder key has NO manifest line; the recogniser's answer is the recomputed founder label hash or no known placeholder at all.
        let founder = ConsensusConstants::founder_checkpoint_keys(network);
        assert_eq!(founder.len(), 1, "{name}: one founder key");
        let recomputed = freeze_network_label_hash(FREEZE_FOUNDER_LABEL, network);
        assert_eq!(line("founder.0.slh_half") == "placeholder", founder[0][32..] == recomputed, "{name}: founder: recogniser vs the recomputed label hash");
        // Pins FREEZE_FOUNDER_LABEL to the code: while the founder half in the constants is the placeholder, the recogniser MUST say so. A typo in the
        // copied label would make both sides above false and the gate call the placeholder clean. Story 23.8 replaces the key and changes this line.
        assert_eq!(line("founder.0.slh_half"), "placeholder", "{name}: founder: the constants still hold the placeholder half (drop this line in Story 23.8)");
        // The city table: any placeholder row exactly where the label says PLACEHOLDER; the rows it sees are the recomputed hashes of the table.
        let placeholder_rows: usize = line("city.rows_placeholder").parse().unwrap();
        let rows = CityKeySet::frozen_for(network).unwrap();
        assert_eq!(line("city.rows"), rows.len().to_string(), "{name}");
        assert_eq!(line("city.rows"), phase1_math::CITY_COUNT.to_string(), "{name}");
        assert_eq!(placeholder_rows, rows.iter().enumerate().filter(|(i, r)| r[32..] == freeze_city_label_hash(*i)).count(), "{name}: city rows");
        assert_eq!(placeholder_rows > 0, inputs.get("artifact.city_keys.status").unwrap().contains("PLACEHOLDER"), "{name}: city table: recogniser vs label");
        assert_eq!(line("city.rows_all_zero"), "0", "{name}");
        // The Python judge reads what the Rust writer wrote (shape agreement): exit 0 or 1, never 2.
        let (code, _, err) = freeze_check_text(name, &report);
        assert!(code == 0 || code == 1, "{name}: the judge could not read the report: {code} {err:?}");
    }
    // LocalNet is exempt by network: the judge says so whatever the report holds.
    let (code, out, err) = freeze_check_text("localnet", &freeze_report_for_network(Network::LocalNet));
    assert!(code == 0 && out.contains("freeze gate for localnet: not applicable"), "{code} {out:?} {err:?}");
}

/// G5, G6: a report of real keys is clean; the same table with one placeholder row is named `1 of 28414`. The keys of `CityKeySet::localnet()` (published
/// and worthless) stand in for real ones: only their SHAPE is used (a hybrid key that is not a known placeholder).
#[test]
fn story_1_28_a_report_of_real_keys_is_clean_and_one_placeholder_row_in_the_city_table_is_named() {
    use crate::chain_storage::city_keys::CityKeySet;
    let mut rows: Vec<[u8; 64]> = CityKeySet::localnet().expect("the LocalNet table").iter().copied().collect();
    assert_eq!(rows.len(), phase1_math::CITY_COUNT);
    let foundation = [rows[0]];
    let founder = [rows[1]];
    let report = freeze_report_from(Network::MainNet, &foundation, &founder, &rows, "Ed25519 half REAL; SLH-DSA half HELD", "HELD (test stand-in)");
    assert!(report.contains("foundation.signer.0.slh_half = not-a-known-placeholder\n") && report.contains("founder.0.slh_half = not-a-known-placeholder\n"), "{report}");
    assert!(report.contains("city.rows_placeholder = 0\n") && report.contains("city.rows_all_zero = 0\n"), "{report}");
    let (code, out, err) = freeze_check_text("mainnet", &report);
    assert!(code == 0 && out.contains("freeze gate for mainnet: clean"), "real keys: {code} {out:?} {err:?}");
    // Row 1,234 replaced by the placeholder row of its index.
    rows[1234][32..].copy_from_slice(&freeze_city_label_hash(1234));
    let report = freeze_report_from(Network::MainNet, &foundation, &founder, &rows, "Ed25519 half REAL; SLH-DSA half HELD", "PLACEHOLDER (one row)");
    assert!(report.contains("city.rows_placeholder = 1\n"), "{report}");
    let (code, out, err) = freeze_check_text("mainnet", &report);
    assert!(code == 1 && out.is_empty() && err.contains("1 of 28414 rows") && err.contains("Story 23.9"), "{code} {out:?} {err:?}");
    // The same placeholder bytes in another row's place are NOT recognised as that row's placeholder (the label hash is per index): the gate names
    // exactly what it knows, and the documents say what it cannot (a random half nobody holds).
    rows[1234][32..].copy_from_slice(&freeze_city_label_hash(1235));
    assert!(freeze_report_from(Network::MainNet, &foundation, &founder, &rows, "HELD", "HELD").contains("city.rows_placeholder = 0\n"));
    // An all-zero half is named as such.
    rows[7][32..].copy_from_slice(&[0u8; 32]);
    let report = freeze_report_from(Network::MainNet, &foundation, &founder, &rows, "HELD", "PLACEHOLDER (one zero row)");
    let (code, _, err) = freeze_check_text("mainnet", &report);
    assert!(code == 1 && err.contains("1 of 28414 rows are all-zero"), "{code} {err:?}");
}

/// G11, G12 (the step's loop): `--freeze-step <dir> <network|none>` fails for the SELECTED network only; a missing or unreadable report fails for any.
#[test]
fn story_1_28_the_freeze_step_fails_for_the_chosen_network_only() {
    let step = |mainnet: &str, testnet: &str, selected: &str, missing: Option<&str>| {
        let dir = tempfile::tempdir().unwrap();
        for (name, fixture) in [("mainnet", mainnet), ("testnet", testnet)] {
            let text = freeze_fixture(fixture).replace("network = mainnet", &format!("network = {name}")).replace("network = testnet", &format!("network = {name}"));
            if missing != Some(name) {
                std::fs::write(dir.path().join(format!("{name}.txt")), text).unwrap();
            }
        }
        if missing != Some("localnet") {
            std::fs::write(dir.path().join("localnet.txt"), freeze_fixture("all_placeholder").replace("network = mainnet", "network = localnet")).unwrap();
        }
        let out = run_freeze_script(&["--freeze-step", dir.path().to_str().unwrap(), selected]);
        (out.status.code().unwrap(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    // Two clean networks: every selection passes and prints three verdicts, LocalNet's `not applicable`.
    for selected in ["none", "mainnet", "testnet", "localnet"] {
        let (code, out, err) = step("real_keys", "real_keys", selected, None);
        assert!(code == 0 && err.is_empty(), "{selected}: {code} {err:?}");
        assert!(out.contains("freeze gate for mainnet: clean") && out.contains("freeze gate for testnet: clean") && out.contains("freeze gate for localnet: not applicable"), "{selected}: {out:?}");
    }
    // MainNet refused: it fails only when selected; otherwise it is a verdict, with its findings, and the others are judged as before.
    let (code, out, err) = step("all_placeholder", "real_keys", "mainnet", None);
    assert!(code == 1 && err.contains("freeze gate for mainnet: Foundation signer 0"), "{code} {out:?} {err:?}");
    for selected in ["none", "testnet", "localnet"] {
        let (code, out, err) = step("all_placeholder", "real_keys", selected, None);
        assert!(code == 0 && err.is_empty(), "{selected}: {code} {err:?}");
        assert!(out.contains("freeze gate for mainnet: refused if frozen") && out.contains("Foundation signer 0") && out.contains("freeze gate for testnet: clean"), "{selected}: {out:?}");
        assert!(!out.contains("FAIL"), "a verdict is not a failure line: {out:?}");
    }
    // TestNet refused: the same, the other way round.
    let (code, _, err) = step("real_keys", "all_placeholder", "testnet", None);
    assert!(code == 1 && err.contains("freeze gate for testnet: "), "{code} {err:?}");
    let (code, out, _) = step("real_keys", "all_placeholder", "mainnet", None);
    assert!(code == 0 && out.contains("freeze gate for testnet: refused if frozen") && out.contains("freeze gate for mainnet: clean"), "{code} {out:?}");
    // A missing report fails the step whichever network is selected (and `none`); an unreadable one does too.
    for gone in ["mainnet", "testnet", "localnet"] {
        for selected in ["none", "localnet"] {
            let (code, _, err) = step("real_keys", "real_keys", selected, Some(gone));
            assert!(code == 1 && err.contains(&format!("freeze gate for {gone}: nothing was extracted")), "{gone}/{selected}: {code} {err:?}");
        }
    }
    let (code, _, err) = step("missing_line", "real_keys", "none", None);
    assert!(code == 1 && err.contains("could not be judged") && err.contains("missing line"), "an unreadable report fails the build: {code} {err:?}");
    // The outer call's last look at step 5c's log: the verdict lines the step prints are the words the guard greps for.
    let (_, out, _) = step("all_placeholder", "real_keys", "none", None);
    for network in ["mainnet", "testnet", "localnet"] {
        assert!(
            out.lines().any(|l| l.starts_with(&format!("   freeze gate for {network}: ")) && (l.ends_with("clean") || l.ends_with("refused if frozen") || l.contains("not applicable"))),
            "{network}: {out:?}"
        );
    }
}

/// D-921 item 2 (G14-G17): a freeze build refuses `--no-vk`, `--no-toolchain-check` and an externally set `AGC_GENESIS_INNER`, each on its own line, in the OUTER
/// call and before any work; the outer call's own inner runs (`AGC_GENESIS_OUTER_PID` = their parent) are not refused; `--freeze-gate` takes either flag.
#[test]
fn story_1_28_a_freeze_build_refuses_no_vk_no_toolchain_check_and_an_external_inner_before_any_work() {
    const NO_VK: &str = "genesis/build.sh: FAIL: a freeze build refuses --no-vk: the verification key is not rebuilt";
    const NO_TC: &str = "genesis/build.sh: FAIL: a freeze build refuses --no-toolchain-check: the toolchain is not checked";
    const INNER: &str = "genesis/build.sh: FAIL: a freeze build refuses an externally set AGC_GENESIS_INNER";
    let lines = |out: &std::process::Output| String::from_utf8_lossy(&out.stderr).lines().map(str::to_string).collect::<Vec<_>>();
    // The flags alone, for every network (LocalNet included: a freeze is a full build).
    for network in ["mainnet", "testnet", "localnet"] {
        let ok = run_freeze_script(&["--freeze-flags-check", network]);
        assert!(ok.status.success() && String::from_utf8_lossy(&ok.stdout).trim_end() == format!("freeze flags for {network}: ok"), "{network}: {ok:?}");
        let out = run_freeze_script(&["--freeze-flags-check", network, "--no-vk"]);
        assert_eq!((out.status.code(), lines(&out)), (Some(1), vec![NO_VK.to_string()]), "{network} G14");
        let out = run_freeze_script(&["--freeze-flags-check", network, "--no-toolchain-check"]);
        assert_eq!((out.status.code(), lines(&out)), (Some(1), vec![NO_TC.to_string()]), "{network} G15");
        let out = run_freeze_script(&["--freeze-flags-check", network, "--no-vk", "--no-toolchain-check"]);
        assert_eq!((out.status.code(), lines(&out)), (Some(1), vec![NO_VK.to_string(), NO_TC.to_string()]), "{network} G17: two lines");
    }
    // G16: an externally set AGC_GENESIS_INNER (no AGC_GENESIS_OUTER_PID, or one that is not the parent's) is refused ...
    let with_env = |envs: &[(&str, &str)]| {
        let mut c = std::process::Command::new("bash");
        c.arg(FREEZE_SCRIPT).args(["--freeze-flags-check", "mainnet"]).env_remove("AGC_GENESIS_INNER").env_remove("AGC_SKIP_PLONK").env_remove("AGC_GENESIS_OUTER_PID");
        for (k, v) in envs {
            c.env(k, v);
        }
        c.output().expect("bash")
    };
    let out = with_env(&[("AGC_GENESIS_INNER", "1")]);
    assert!(out.status.code() == Some(1) && lines(&out).len() == 1 && lines(&out)[0].starts_with(INNER), "{out:?}");
    let out = with_env(&[("AGC_GENESIS_INNER", "1"), ("AGC_GENESIS_OUTER_PID", "1")]);
    assert!(out.status.code() == Some(1) && lines(&out)[0].starts_with(INNER), "a pid that is not the parent's: {out:?}");
    // ... and the outer call's own inner run is not: its parent's pid is AGC_GENESIS_OUTER_PID (the trailing `exit` keeps bash from exec-ing the child).
    let out = std::process::Command::new("bash")
        .args(["-c", "AGC_GENESIS_OUTER_PID=$$ AGC_GENESIS_INNER=1 bash \"$0\" --freeze-flags-check mainnet; rc=$?; exit $rc", FREEZE_SCRIPT])
        .env_remove("AGC_GENESIS_INNER")
        .env_remove("AGC_SKIP_PLONK")
        .output()
        .expect("bash");
    assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains("freeze flags for mainnet: ok"), "the outer call's own inner run is not refused: {out:?}");
    // A variable that leaves checks of the toolchain out is refused like the flag that leaves them all out.
    let out = with_env(&[("AGC_SKIP_PLONK", "1")]);
    assert!(out.status.code() == Some(1) && lines(&out).len() == 1 && lines(&out)[0].contains("refuses AGC_SKIP_PLONK"), "{out:?}");
    // The real thing, in the outer call and before any work: the refusal line is the FIRST stderr line, stdout is empty, nothing is built (it returns at once).
    for (args, env_inner, first) in [
        (&["--freeze", "mainnet", "--no-vk"][..], false, NO_VK),
        (&["--freeze", "testnet", "--no-vk"][..], false, NO_VK),
        (&["--freeze", "localnet", "--no-vk"][..], false, NO_VK),
        (&["--freeze", "mainnet", "--no-toolchain-check"][..], false, NO_TC),
        (&["--freeze", "mainnet", "--no-vk", "--no-toolchain-check"][..], false, NO_VK),
        (&["--freeze", "mainnet"][..], true, INNER),
    ] {
        let mut c = std::process::Command::new("bash");
        c.arg(FREEZE_SCRIPT).args(args).env_remove("AGC_GENESIS_INNER").env_remove("AGC_SKIP_PLONK").env_remove("AGC_GENESIS_OUTER_PID");
        if env_inner {
            c.env("AGC_GENESIS_INNER", "1");
        }
        let started = std::time::Instant::now();
        let out = c.output().expect("bash");
        assert!(started.elapsed() < std::time::Duration::from_secs(60), "{args:?}: the refusal must come before any build");
        assert!(out.status.code() == Some(1) && out.stdout.is_empty(), "{args:?} {env_inner}: {out:?}");
        assert!(lines(&out)[0].starts_with(first), "{args:?}: the refusal line is first: {:?}", lines(&out));
        assert!(!String::from_utf8_lossy(&out.stderr).contains("freeze gate for"), "{args:?}: no gate ran before the refusal");
    }
    // `--freeze-gate` builds nothing and reads no key: the flags are not refused there (G19). A usage error is exit 2.
    let out = run_freeze_script(&["--freeze-gate", "bogus"]);
    assert_eq!(out.status.code(), Some(2));
    let out = run_freeze_script(&["--freeze", "bogus"]);
    assert_eq!(out.status.code(), Some(2));
    // G18, through the gate: Story 6.7's TESTNET-HELD city status is clean for TestNet.
    let (code, out, _) = freeze_check_text("testnet", &freeze_fixture("city_label_testnet_held"));
    assert!(code == 0 && out.contains("freeze gate for testnet: clean"), "{code} {out:?}");
}
