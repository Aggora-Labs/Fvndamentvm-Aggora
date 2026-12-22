//! T6: the cheap replay that runs in ordinary local CI on every relevant change, on the pinned stable toolchain: every generated seed and every committed corpus input of
//! every target, through its check, under the guard allocator. A decoder change that breaks a seed (a panic, an allocation sized by a length field, a re-encoding that
//! differs) fails here, without a fuzzer.
mod common;
use agc_fuzz_targets::{alloc_guard::guard_installed, install_guard_allocator, registry::targets};
use common::*;

install_guard_allocator!();

#[test]
fn the_guard_allocator_is_this_binarys_allocator() {
    assert!(guard_installed());
}

#[test]
fn every_seed_and_corpus_input_replays_clean() {
    assert!(guard_installed());
    let mut failures = Vec::new();
    let mut total = 0usize;
    for t in targets() {
        let inputs = inputs_of(t.name);
        assert!(!inputs.is_empty(), "target {} has no seed: a target ships with its seeds (fuzz/seed_corpus.py, examples/make_seeds.rs)", t.name);
        for path in inputs {
            let data = std::fs::read(&path).unwrap();
            total += 1;
            if let Err(why) = run(t.check, &data) {
                failures.push(format!("{}: {}: {why}", t.name, path.display()));
            }
        }
    }
    assert!(failures.is_empty(), "{} of {total} inputs failed:\n{}", failures.len(), failures.join("\n"));
    eprintln!("replayed {total} seeds and corpus inputs across {} targets", targets().len());
}

#[test]
fn every_committed_artifact_replays_clean_unless_its_finding_is_open() {
    assert!(guard_installed());
    let dir = crate_dir().join("fuzz").join("artifacts");
    let mut failures = Vec::new();
    for t in targets() {
        for path in read_dir_sorted(&dir.join(t.name)) {
            if path.extension().is_some_and(|e| e == "open") || path.file_name().is_some_and(|n| n == ".gitkeep") {
                continue;
            }
            let open = path.with_file_name(format!("{}.open", path.file_name().unwrap().to_string_lossy()));
            if open.exists() {
                continue;
            }
            if let Err(why) = run(t.check, &std::fs::read(&path).unwrap()) {
                failures.push(format!("{}: {}: {why}", t.name, path.display()));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_documented_boundary_of_each_fixed_size_decoder_holds() {
    use tari_core::validation::payment::{PaymentTransaction, TwoInputPayment, PAIR_TWO_INPUT_WIRE_LEN, PAIR_WIRE_LEN};
    // Story 24.7a P6: the seeds are the pair-key payments of the regenerated corpus (flag 0: 751 B and 793 B; the two-input corpus's first case is a first payment of 1,593 B, so the 793 B seed is its fourth).
    let one = std::fs::read(crate_dir().join("seeds/payment_wire/py-wire-00-valid")).unwrap();
    let two = std::fs::read(crate_dir().join("seeds/two_input_wire/py-wire-03-double_spend_second")).unwrap();
    assert_eq!(one.len(), PAIR_WIRE_LEN);
    assert!(PaymentTransaction::from_wire_bytes(&one).is_ok(), "the committed real payment decodes");
    for bad in [&one[..0], &one[..1], &one[..PAIR_WIRE_LEN - 1]] {
        assert!(PaymentTransaction::from_wire_bytes(bad).is_err());
    }
    let mut over = one.clone();
    over.push(0);
    assert!(PaymentTransaction::from_wire_bytes(&over).is_err());
    assert_eq!(two.len(), PAIR_TWO_INPUT_WIRE_LEN);
    assert!(TwoInputPayment::from_wire_bytes(&two).is_ok());
    let mut over2 = two.clone();
    over2.push(0);
    assert!(TwoInputPayment::from_wire_bytes(&over2).is_err());
    assert!(TwoInputPayment::from_wire_bytes(&two[..PAIR_TWO_INPUT_WIRE_LEN - 1]).is_err());
    // The checkpoint: 41 B is the minimum (no signature), and one signature adds 7,984 B (Story 23.5: a 64-byte hybrid key and a 7,920-byte signature).
    use tari_core::consensus::checkpoints::Checkpoint;
    assert!(Checkpoint::from_wire(&[0u8; 40]).is_err());
    assert!(Checkpoint::from_wire(&[0u8; 41]).is_ok());
    assert!(Checkpoint::from_wire(&[0u8; 42]).is_err());
    let max = 41 + 4 * 7984;
    let mut full = vec![0u8; max];
    full[40] = 4;
    assert!(Checkpoint::from_wire(&full).is_ok());
    assert!(Checkpoint::from_wire(&vec![0u8; max + 1]).is_err());
    // Five signatures are refused even when the bytes are all there (D-846).
    let mut five = vec![0u8; 41 + 5 * 7984];
    five[40] = 5;
    assert!(Checkpoint::from_wire(&five).is_err());
}

#[test]
fn the_verifying_key_decoder_makes_no_allocation_near_its_limit() {
    // The vk decoder's limit is its own constant (`VK_ALLOC_LIMIT`, a flat 1 MiB): a key of 34 KB names a domain size, and a decoder that sized a table by it would show here.
    use agc_fuzz_targets::alloc_guard::{largest, reset};
    assert!(guard_installed());
    for name in ["py-agc_payment-vk", "py-agc_payment2-vk"] {
        let data = std::fs::read(crate_dir().join("seeds/vk").join(name)).unwrap();
        reset();
        assert!(agc_plonk_verifier::VerifyingKey::from_bytes(&data).is_ok() || agc_plonk_verifier::VerifyingKey::from_bytes_for(agc_plonk_verifier::Shape::TwoInput, &data).is_ok(), "{name} parses under one shape");
        let big = largest();
        eprintln!("{name}: the largest single allocation of the decoder is {big} bytes (limit {})", agc_fuzz_targets::checks::VK_ALLOC_LIMIT);
        assert!(big * 4 <= agc_fuzz_targets::checks::VK_ALLOC_LIMIT, "{name}: {big} B is within a factor 4 of the limit: raise it with a written reason, or find the table");
    }
}

#[test]
fn the_honest_merge_mining_seeds_are_accepted_so_the_accept_branch_is_reached() {
    // Story 19.8: a target whose seeds are all refused asserts nothing behind the first refusal.
    use agc_fuzz_targets::checks::mm_accepts;
    for name in ["rs-honest-1-tx", "rs-honest-2-tx", "rs-honest-5-tx", "rs-honest-14-tx", "rs-honest-two-chains"] {
        let data = std::fs::read(crate_dir().join("seeds/monero_pow_data").join(name)).unwrap();
        assert!(mm_accepts(&data), "{name} must be accepted by verify_header");
    }
    let refused = std::fs::read(crate_dir().join("seeds/monero_pow_data/rs-tag-for-another-header")).unwrap();
    assert!(!mm_accepts(&refused));
}

#[test]
fn the_extra_field_guard_can_fail_on_the_librarys_own_parser() {
    // Story 19.8: the red control. The `monero` library reserves what a 6 byte field claims; under the same guard the target puts the bounded parser, that is a failure.
    use agc_fuzz_targets::alloc_guard::check;
    use monero::blockdata::transaction::{ExtraField, RawExtraField};
    assert!(guard_installed());
    let data = std::fs::read(crate_dir().join("seeds/monero_extra_field/py-claims-32-mib-tag-02-nothing-after")).unwrap();
    let raw = RawExtraField(data.clone());
    let panic = std::panic::catch_unwind(|| check(data.len(), "library parser", || ExtraField::try_parse(&raw)))
        .expect_err("the guard must fail on the library's parser");
    // The guard's own `assert!` message (alloc_guard.rs, `check_with_limit`): a formatted panic, so a `String`. Any other panic is not this control.
    let message = panic.downcast_ref::<String>().expect("a formatted panic message");
    assert!(message.starts_with("library parser: one allocation of ") && message.contains(" bytes, over the limit of "), "another panic: {message}");
}

#[test]
fn the_honest_merkle_proof_seeds_are_accepted() {
    // Story 19.8: `rs-tree-of-<n>-last-leaf` is the node's own `create_merkle_proof` behind its chain count byte.
    use agc_fuzz_targets::checks::{mm_accepts_merkle_proof, mm_bound_walk_accepts};
    for leaves in [1u8, 2, 3, 5, 13] {
        let data = std::fs::read(crate_dir().join(format!("seeds/monero_merkle_proof/rs-tree-of-{leaves}-last-leaf"))).unwrap();
        assert_eq!(data[0], leaves);
        assert!(mm_accepts_merkle_proof(&data[1..]), "tree of {leaves}: from_header must accept the honest proof's bytes");
        assert!(mm_bound_walk_accepts(leaves, &data[1..]), "tree of {leaves}: the bound walk must accept the honest proof");
    }
}

#[test]
fn the_honest_extra_field_seeds_parse() {
    use agc_fuzz_targets::checks::mm_extra_field_tags;
    for (name, tags) in [("rs-template-coinbase", 0usize), ("rs-template-coinbase-with-tag", 1), ("py-mm-tag-canonical", 1)] {
        let data = std::fs::read(crate_dir().join("seeds/monero_extra_field").join(name)).unwrap();
        assert_eq!(mm_extra_field_tags(&data), Ok(tags), "{name} must parse Ok");
    }
}

#[test]
fn dw_1386_a_wrong_merge_mining_size_byte_still_parses_today() {
    // Pins TODAY's behaviour (DW-1386, open): `03 00 00 || 32 B` says its size is 0, and it parses. The ignored regression of this input passes today only because of the
    // allowance in `check_monero_extra_field`.
    use monero::{
        blockdata::transaction::{ExtraField, RawExtraField, SubField},
        consensus::Encodable,
    };
    const NOTE: &str = "DW-1386 changed: whoever tightens the parser must also remove the size-byte allowance in check_monero_extra_field, delete \
                        fuzz/fuzz/artifacts/monero_extra_field/mm-tag-size-byte-ignored.open and replace this test";
    let data = std::fs::read(crate_dir().join("fuzz/artifacts/monero_extra_field/mm-tag-size-byte-ignored")).unwrap();
    assert_eq!(data.len(), 35);
    assert_eq!(&data[..3], &[0x03, 0x00, 0x00]);
    let raw = RawExtraField(data.clone());
    let tag = SubField::MergeMining(monero::VarInt(0), monero::Hash::from_slice(&data[3..]));
    let fields = agc_fuzz_targets::checks::mm_parse_extra_field(&raw).unwrap_or_else(|_| panic!("{NOTE}"));
    assert_eq!(fields, ExtraField(vec![tag.clone()]), "{NOTE}");
    // The encoder writes 33 where the input says 0, and nothing else differs.
    let mut again = Vec::new();
    tag.consensus_encode(&mut again).unwrap();
    let mut expected = data;
    expected[1] = 33;
    assert_eq!(again, expected, "{NOTE}");
}

#[test]
fn testnet_and_mainnet_hold_the_merge_mining_constants_the_targets_run_under() {
    // Story 19.8: the targets run under `MM_NETWORK` alone. This is what makes that stand for the other two: the four constants the merge-mining checks read, in every
    // constants entry of every network.
    use agc_fuzz_targets::checks::mm_context;
    use tari_common::configuration::Network;
    use tari_core::consensus::BaseNodeConsensusManager;
    let flags = |manager: &BaseNodeConsensusManager| -> Vec<(bool, bool, bool, usize)> {
        manager
            .consensus_constants_vec()
            .iter()
            .map(|c| {
                (
                    c.aux_chain_merkle_proof_depth_binding(),
                    c.strict_merkle_tree_parameter_decoding(),
                    c.derive_monero_coinbase_hasher(),
                    c.max_extra_field_size(),
                )
            })
            .collect()
    };
    let targets_run_under = flags(&mm_context().rules)[0];
    for network in [Network::LocalNet, Network::TestNet, Network::MainNet] {
        let manager = BaseNodeConsensusManager::builder(network).build().expect("the network's rules");
        let entries = flags(&manager);
        assert!(!entries.is_empty(), "{network}: no constants entry");
        for (i, entry) in entries.iter().enumerate() {
            assert_eq!(*entry, targets_run_under, "{network}, constants entry {i}: the merge-mining constants differ from the ones the targets run under");
        }
    }
}

#[test]
fn the_honest_key_seeds_are_accepted_so_the_accept_branches_are_reached() {
    // Story 23.6: the sealed store's header in both versions, and the hybrid public file.
    let seed = |name: &str| std::fs::read(crate_dir().join("seeds/key_file").join(name)).unwrap();
    for (name, version) in [("py-store-v1", 1), ("py-store-v2", 2)] {
        assert_eq!(agc_node::key_store::judge_header(&seed(name)), Ok(version), "{name}");
    }
    for name in ["py-public-hybrid", "py-public-hybrid-no-newline"] {
        assert!(agc_node::keygen::parse_public_file(&seed(name)).is_ok(), "{name}");
    }
    assert!(agc_node::keygen::parse_public_file(&seed("py-public-ssh-ed25519")).unwrap_err().contains("D-844"));
}
