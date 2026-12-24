//! Story 17.6 (D-828, D-827 R4): `docs/consensus-register.md` is checked against the code.
//!
//! Four findings of the external audit (EA-2, DR-3, DR-8, DR-9, and DW-896 with them) were each right until something they rested on moved.
//! The register writes down every consensus constant (inherited ones included) and about 25 security arguments with the value each premise
//! was REVIEWED at; this module makes a test go red when the code and the register part, or when a premise moves and its argument does not.
//!
//! ⛔ Every value here is READ from the code (or, for the Go circuit and the Monero rules, from the one file that holds it); a literal is typed
//! only where a fact belongs to somebody else (Monero's seed lifetime) and says so. `docs/mechanisms.md` section 2 stays the definition site:
//! its rows are CITED in the register, with the Story 16.5 pin that covers each (`reference/phase1-math/tests/constants_coupling.rs`).
//!
//! Story 17.24 (D-828, DW-897) adds the other half: every row of class `consensus` is a genesis input. [`CARRIERS`] says which line of
//! `genesis/MANIFEST.<network>.inputs` carries each, and a row with none, or a line whose value is not the code's, turns the test red.
//!
//! A register or a lint changes no validity rule and no genesis byte. The lint's path list is `docs/consensus-paths.txt`, which Story 17.5's
//! commit hook reads too.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use tari_common::configuration::Network;
use tari_core::{
    blocks::genesis_manifest::{rule_inputs, Inputs},
    chain_storage::{
        agc_state::{pow_gate, MAX_BRANCH_BYTES, MAX_BRANCH_LEN, MAX_REWIND_DEPTH},
        roots::ROOT_WINDOW_LEN,
    },
    consensus::checkpoints::{MAX_PENDING_CHECKPOINTS, WORK_PARITY_PERCENT},
    proof_of_work::lwma_diff::LWMA_MAX_BLOCK_TIME_RATIO,
    validation::payment::{GENESIS_VK_SHA256, GENESIS_VK_TWO_INPUT_SHA256, PAIR_WIRE_LEN, ROSTER_SIZE},
};
use tari_transaction_components::{
    consensus::{
        consensus_constants::{
            AGC_ASSUMED_LAUNCH_HASHRATE,
            AGC_COINBASE_MATURITY_LOCALNET,
            AGC_COINBASE_MATURITY_MAINNET,
            AGC_COINBASE_MATURITY_TESTNET,
            AGC_DIFFICULTY_BLOCK_WINDOW,
            AGC_DIFFICULTY_RISE_CAP_PERMILLE,
            AGC_MIN_DIFFICULTY_MAINNET,
            AGC_TARGET_BLOCK_TIME,
            MAX_MONERO_COINBASE_PREFIX_SIZE,
        },
        ConsensusConstants,
    },
    tari_proof_of_work::PowAlgorithm,
};

// Story 26.1: every constant of the consensus directories has a row here, or an entry that says why not.
mod inventory;

const REGISTER: &str = include_str!("../../../../docs/consensus-register.md");
const PATHS: &str = include_str!("../../../../docs/consensus-paths.txt");
const MECHANISMS: &str = include_str!("../../../../docs/mechanisms.md");
const COUPLING: &str = include_str!("../../../../reference/phase1-math/tests/constants_coupling.rs");
const GO_PAYMENT_PARAMS: &str = include_str!("../../../../circuits/plonk/payment/params.go");
const GO_PAYMENT2_PARAMS: &str = include_str!("../../../../circuits/plonk/payment2/params.go");
const POSEIDON2_CONSTANTS: &str = include_str!("../../../../poseidon2/src/constants.rs");
const POSEIDON2_GOLDEN: &str = include_str!("../../../../poseidon2/golden/hashing-golden.txt");

/// Every source file whose `pub const`s are consensus or live beside consensus: a new one with no register row fails the completeness test (R4).
const SCANNED: &[(&str, &str)] = &[
    ("consensus_constants.rs", include_str!("../../../base_layer/transaction_components/src/consensus/consensus_constants.rs")),
    ("roots.rs", include_str!("../../../base_layer/core/src/chain_storage/roots.rs")),
    ("pow_gate.rs", include_str!("../../../base_layer/core/src/chain_storage/agc_state/pow_gate.rs")),
    ("agc_state/mod.rs", include_str!("../../../base_layer/core/src/chain_storage/agc_state/mod.rs")),
    ("city_keys.rs", include_str!("../../../base_layer/core/src/chain_storage/city_keys.rs")),
    ("checkpoints.rs", include_str!("../../../base_layer/core/src/consensus/checkpoints.rs")),
    ("payment/mod.rs", include_str!("../../../base_layer/core/src/validation/payment/mod.rs")),
    ("payment/wire_pair.rs", include_str!("../../../base_layer/core/src/validation/payment/wire_pair.rs")),
    ("agc-constants lib.rs", include_str!("../../../../constants/src/lib.rs")),
];

/// Facts that are Monero's, not ours: no code of this repository holds them, so the test pins them here, once, and an argument names them.
/// Changing one is a decision about an assumption, and the argument rows that name it must be re-read.
const MONERO_SEED_EPOCH_BLOCKS: u128 = 2_048;
const MONERO_SEED_LAG_BLOCKS: u128 = 64;
const MONERO_BLOCK_TARGET_SECONDS: u128 = 120;

const NETS: [(&str, Network); 3] = [("main", Network::MainNet), ("test", Network::TestNet), ("local", Network::LocalNet)];

// ---------------------------------------------------------------------------------------------------------------------------------------
// Reading the code
// ---------------------------------------------------------------------------------------------------------------------------------------

/// One value per network, written as one token: `540` when all three agree, else `main=1,test=2,local=3` (no spaces: the register's cells
/// are split on spaces around bars and its premises on backticks).
fn per_net(f: impl Fn(Network) -> String) -> String {
    let v: Vec<String> = NETS.iter().map(|(_, n)| f(*n)).collect();
    if v.iter().all(|x| *x == v[0]) {
        v[0].clone()
    } else {
        NETS.iter().zip(&v).map(|((name, _), x)| format!("{name}={x}")).collect::<Vec<_>>().join(",")
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256_hex(text: &str) -> String {
    use sha2::{Digest, Sha256};
    hex(&Sha256::digest(text.as_bytes()))
}

/// The value of `NAME = <digits>` in a Go file (the circuit's constants live in Go).
fn go_const(src: &str, name: &str) -> u128 {
    for line in src.lines() {
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix(name) {
            let rest = rest.trim_start();
            if let Some(rest) = rest.strip_prefix('=') {
                let digits: String = rest.trim_start().chars().take_while(char::is_ascii_digit).collect();
                if !digits.is_empty() {
                    return digits.parse().expect("digits");
                }
            }
        }
    }
    panic!("{name} not found in a Go file");
}

fn json_scalar(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::String(s) => s.clone(),
        // Story 19.2c: an `Option` field that holds nothing (`randomx_v2_first_major_version`), as the manifest renders it.
        serde_json::Value::Null => "none".to_string(),
        _ => "structure".to_string(),
    }
}

/// Every named value the register may name, read from the code. The key is the register's row name or a premise name.
fn code_values() -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    let mut put = |k: &str, v: String| {
        assert!(m.insert(k.to_string(), v).is_none(), "{k} put twice");
    };

    // ---- the inherited `ConsensusConstants` fields: every field, by name, read through serde (the fields are private) ----
    let json: Vec<(Network, serde_json::Value)> = NETS
        .iter()
        .map(|(_, n)| (*n, serde_json::to_value(ConsensusConstants::for_network_at_height(*n, 0)).expect("constants serialise")))
        .collect();
    let keys: BTreeSet<String> = json.iter().flat_map(|(_, v)| v.as_object().expect("an object").keys().cloned()).collect();
    for k in &keys {
        let v = per_net(|n| json_scalar(&json.iter().find(|(x, _)| *x == n).expect("net").1[k.as_str()]));
        put(k, v);
    }
    // ---- the proof-of-work row of the one algorithm (a map in the struct) ----
    put("min_difficulty", per_net(|n| ConsensusConstants::for_network_at_height(n, 0).min_pow_difficulty(PowAlgorithm::RandomXM).as_u64().to_string()));
    put("max_difficulty", per_net(|n| ConsensusConstants::for_network_at_height(n, 0).max_pow_difficulty(PowAlgorithm::RandomXM).as_u64().to_string()));
    put("POW_ALGO_COUNT", per_net(|n| ConsensusConstants::for_network_at_height(n, 0).pow_algo_count().to_string()));
    put("target_time", per_net(|n| ConsensusConstants::for_network_at_height(n, 0).pow_target_block_interval(PowAlgorithm::RandomXM).to_string()));

    // ---- module-level consts of the scanned files ----
    put("MAINNET_PRE_MINE_VALUE", tari_transaction_components::consensus::consensus_constants::MAINNET_PRE_MINE_VALUE.as_u64().to_string());
    put("POW_BACKOFF_CAP", tari_transaction_components::consensus::consensus_constants::POW_BACKOFF_CAP.to_string());
    put("POW_BACKOFF_DISABLED", tari_transaction_components::consensus::consensus_constants::POW_BACKOFF_DISABLED.to_string());
    put("AGC_TARGET_BLOCK_TIME", AGC_TARGET_BLOCK_TIME.to_string());
    put("AGC_DIFFICULTY_BLOCK_WINDOW", AGC_DIFFICULTY_BLOCK_WINDOW.to_string());
    put("AGC_DIFFICULTY_RISE_CAP_PERMILLE", AGC_DIFFICULTY_RISE_CAP_PERMILLE.to_string());
    put("AGC_MIN_DIFFICULTY_MAINNET", AGC_MIN_DIFFICULTY_MAINNET.to_string());
    put("AGC_ASSUMED_LAUNCH_HASHRATE", AGC_ASSUMED_LAUNCH_HASHRATE.to_string());
    put("UNSCHEDULED_ACTIVATION_HEIGHT", tari_transaction_components::consensus::consensus_constants::UNSCHEDULED_ACTIVATION_HEIGHT.to_string());
    put("MAX_MONERO_COINBASE_PREFIX_SIZE", MAX_MONERO_COINBASE_PREFIX_SIZE.to_string());
    put("AGC_COINBASE_MATURITY_MAINNET", AGC_COINBASE_MATURITY_MAINNET.to_string());
    put("AGC_COINBASE_MATURITY_TESTNET", AGC_COINBASE_MATURITY_TESTNET.to_string());
    put("AGC_COINBASE_MATURITY_LOCALNET", AGC_COINBASE_MATURITY_LOCALNET.to_string());
    put("FOUNDER_CHECKPOINT_KEYS_MAINNET", hex(&tari_transaction_components::consensus::consensus_constants::FOUNDER_CHECKPOINT_KEYS_MAINNET.concat()[..8]) + "...");
    put("FOUNDER_CHECKPOINT_KEYS_TESTNET", hex(&tari_transaction_components::consensus::consensus_constants::FOUNDER_CHECKPOINT_KEYS_TESTNET.concat()[..8]) + "...");
    put("FOUNDER_CHECKPOINT_KEYS_LOCALNET", format!("{}keys", tari_transaction_components::consensus::consensus_constants::FOUNDER_CHECKPOINT_KEYS_LOCALNET.len()));
    put("FOUNDER_CHECKPOINT_THRESHOLD", tari_transaction_components::consensus::consensus_constants::FOUNDER_CHECKPOINT_THRESHOLD.to_string());
    put("AGC_CHECKPOINT_RETIREMENT_H_MAINNET", tari_transaction_components::consensus::consensus_constants::AGC_CHECKPOINT_RETIREMENT_H_MAINNET.to_string());
    put("AGC_CHECKPOINT_RETIREMENT_H_TESTNET", tari_transaction_components::consensus::consensus_constants::AGC_CHECKPOINT_RETIREMENT_H_TESTNET.to_string());
    put("AGC_CHECKPOINT_RETIREMENT_H_LOCALNET", tari_transaction_components::consensus::consensus_constants::AGC_CHECKPOINT_RETIREMENT_H_LOCALNET.to_string());
    put("AGC_MAIN_CURVE_TOTAL", tari_transaction_components::consensus::consensus_constants::AGC_MAIN_CURVE_TOTAL.to_string());
    put("FOUNDER_COMPILED_CHECKPOINTS_MAINNET", format!("{}entries", tari_transaction_components::consensus::consensus_constants::FOUNDER_COMPILED_CHECKPOINTS_MAINNET.len()));
    put("FOUNDER_COMPILED_CHECKPOINTS_TESTNET", format!("{}entries", tari_transaction_components::consensus::consensus_constants::FOUNDER_COMPILED_CHECKPOINTS_TESTNET.len()));
    put("FOUNDER_COMPILED_CHECKPOINTS_LOCALNET", format!("{}entries", tari_transaction_components::consensus::consensus_constants::FOUNDER_COMPILED_CHECKPOINTS_LOCALNET.len()));

    put("ROOT_WINDOW_LEN", ROOT_WINDOW_LEN.to_string());
    put("MAX_REWIND_DEPTH", MAX_REWIND_DEPTH.to_string());
    put("MAX_BRANCH_LEN", MAX_BRANCH_LEN.to_string());
    put("MAX_BRANCH_BYTES", MAX_BRANCH_BYTES.to_string());
    put("FORMAT_VERSION", tari_core::chain_storage::agc_state::FORMAT_VERSION.to_string());
    put("RESYNC_FROM_SCRATCH", "text".to_string());

    put("VERIFIED_HEADERS_CAPACITY", pow_gate::VERIFIED_HEADERS_CAPACITY.to_string());
    put("SEED_BUCKET_BURST", pow_gate::SEED_BUCKET_BURST.to_string());
    put("SEED_REFILL", format!("{}s", pow_gate::SEED_REFILL.as_secs()));
    put("SEED_CREDIT_CAP", pow_gate::SEED_CREDIT_CAP.to_string());
    put("SEED_CREDIT_LEDGER", pow_gate::SEED_CREDIT_LEDGER.to_string());
    put("SEED_CREDIT_OUTBOUND", pow_gate::SEED_CREDIT_OUTBOUND.to_string());
    put("SEED_DIALLED_BURST", pow_gate::SEED_DIALLED_BURST.to_string());
    put("SEED_DIALLED_REFILL", format!("{}s", pow_gate::SEED_DIALLED_REFILL.as_secs()));
    put("PIN_WINDOW", pow_gate::PIN_WINDOW.to_string());

    put("CITY_KEYS_SHA256", tari_core::chain_storage::city_keys::CITY_KEYS_SHA256.to_string());
    // Story 6.7a (D-921 (c)): TestNet's own table, a byte copy of MainNet's until Story 6.7 replaces it.
    put("CITY_KEYS_TESTNET_SHA256", tari_core::chain_storage::city_keys::CITY_KEYS_TESTNET_SHA256.to_string());
    put("CITY_KEYS_LOCALNET_SHA256", tari_core::chain_storage::city_keys::CITY_KEYS_LOCALNET_SHA256.to_string());
    put("CITY_KEY_BYTES", tari_core::chain_storage::city_keys::CITY_KEY_BYTES.to_string());
    put("CITY_SIGNATURE_BYTES", tari_core::chain_storage::city_keys::CITY_SIGNATURE_BYTES.to_string());
    put("HYBRID_CONTEXT", String::from_utf8_lossy(phase1_math::HYBRID_CONTEXT).into_owned());
    put("HYBRID_SLH_DSA_PARAMETER_SET", tari_core::chain_storage::city_keys::HYBRID_PARAMETER_SET.to_string());
    put("K1_KEY_BYTES", tari_core::chain_storage::city_keys::K1_KEY_BYTES.to_string());
    put("K1_SIGNATURE_BYTES", tari_core::chain_storage::city_keys::K1_SIGNATURE_BYTES.to_string());
    put("REKEY_FOUNDER_SIGNATURES", tari_core::chain_storage::foundation::rekey::REKEY_FOUNDER_SIGNATURES.to_string());

    put("WORK_PARITY_PERCENT", WORK_PARITY_PERCENT.to_string());
    put("CHECKPOINT_DOMAIN", String::from_utf8_lossy(tari_core::consensus::checkpoints::CHECKPOINT_DOMAIN).into_owned());
    put("MAX_PENDING_CHECKPOINTS", MAX_PENDING_CHECKPOINTS.to_string());
    put("MAX_CHECKPOINT_SIGNATURES", tari_core::consensus::checkpoints::MAX_CHECKPOINT_SIGNATURES.to_string());
    put("CHECKPOINT_WIRE_HEADER_BYTES", tari_core::consensus::checkpoints::CHECKPOINT_WIRE_HEADER_BYTES.to_string());
    put("CHECKPOINT_SIGNATURE_WIRE_BYTES", tari_core::consensus::checkpoints::CHECKPOINT_SIGNATURE_WIRE_BYTES.to_string());
    put("MAX_CHECKPOINT_WIRE_BYTES", tari_core::consensus::checkpoints::MAX_CHECKPOINT_WIRE_BYTES.to_string());

    use tari_core::validation::payment as pay;
    put("ROSTER_SIZE", ROSTER_SIZE.to_string());
    put("CT_LEN", pay::CT_LEN.to_string());
    put("PAIR_TAG_LEN", pay::PAIR_TAG_LEN.to_string());
    put("PAIR_TRAILER_LEN", pay::PAIR_TRAILER_LEN.to_string());
    put("GENESIS_VK", format!("{}bytes", pay::GENESIS_VK.len()));
    put("GENESIS_VK_SHA256", GENESIS_VK_SHA256.to_string());
    put("GENESIS_VK_TWO_INPUT", format!("{}bytes", pay::GENESIS_VK_TWO_INPUT.len()));
    put("GENESIS_VK_TWO_INPUT_SHA256", GENESIS_VK_TWO_INPUT_SHA256.to_string());
    put("PARALLEL_MIN_JOBS", pay::PARALLEL_MIN_JOBS.to_string());
    put("MAX_VERIFY_WORKERS", pay::MAX_VERIFY_WORKERS.to_string());
    put("BN254_FR_MODULUS_BE", hex(&pay::BN254_FR_MODULUS_BE));
    put("PROOF_LEN", pay::PROOF_LEN.to_string());
    put("PAIR_STATEMENT_LEN", pay::PAIR_STATEMENT_LEN.to_string());
    put("PAIR_WIRE_LEN", PAIR_WIRE_LEN.to_string());
    put("PAIR_FIRST_WIRE_LEN", pay::PAIR_FIRST_WIRE_LEN.to_string());
    put("MAX_PAYMENT_WIRE_LEN", pay::MAX_PAYMENT_WIRE_LEN.to_string());
    put("RESERVED_BYTE0_MIN", (pay::BN254_FR_MODULUS_BE[0] + 1).to_string());
    put("PAIR_TWO_INPUT_STATEMENT_LEN", pay::PAIR_TWO_INPUT_STATEMENT_LEN.to_string());
    put("PAIR_TWO_INPUT_WIRE_LEN", pay::PAIR_TWO_INPUT_WIRE_LEN.to_string());
    put("PAIR_TWO_INPUT_FIRST_WIRE_LEN", pay::PAIR_TWO_INPUT_FIRST_WIRE_LEN.to_string());
    put("PAIR_PUBLIC_INPUTS", pay::PAIR_PUBLIC_INPUTS.to_string());
    put("PAIR_TWO_INPUT_PUBLIC_INPUTS", pay::PAIR_TWO_INPUT_PUBLIC_INPUTS.to_string());
    put("LABEL_TWO_INPUT_TRANSACTION", pay::LABEL_TWO_INPUT_TRANSACTION.to_string());

    put("AGC_BLOCKS_PER_EPOCH_MAINNET", agc_constants::AGC_BLOCKS_PER_EPOCH_MAINNET.to_string());
    put("AGC_BLOCKS_PER_EPOCH_TESTNET", agc_constants::AGC_BLOCKS_PER_EPOCH_TESTNET.to_string());
    put("AGC_BLOCKS_PER_EPOCH_LOCALNET", agc_constants::AGC_BLOCKS_PER_EPOCH_LOCALNET.to_string());
    put("AGC_FIRST_RELEASE_DEPTH_MAINNET", agc_constants::AGC_FIRST_RELEASE_DEPTH_MAINNET.to_string());
    put("AGC_FIRST_RELEASE_DEPTH_TESTNET", agc_constants::AGC_FIRST_RELEASE_DEPTH_TESTNET.to_string());
    put("AGC_FIRST_RELEASE_DEPTH_LOCALNET", agc_constants::AGC_FIRST_RELEASE_DEPTH_LOCALNET.to_string());

    // ---- the circuit's constants (Go, one file each; changing one is a new verification key) ----
    put("GO_TREE_DEPTH", go_const(GO_PAYMENT_PARAMS, "TreeDepth").to_string());
    put("GO_CITY_BITS", go_const(GO_PAYMENT_PARAMS, "CityBits").to_string());
    put("GO_PAYMENT_POWERS", go_const(GO_PAYMENT_PARAMS, "Powers").to_string());
    put("GO_PAYMENT2_POWERS", go_const(GO_PAYMENT2_PARAMS, "Powers").to_string());
    put("POSEIDON2_CONSTANTS_SHA256", sha256_hex(POSEIDON2_CONSTANTS));
    // D-925 item 4: the circuit-only Poseidon2 tags (Story 26.1).
    put("TAG_PK_ASCII", tari_core::chain_storage::poseidon2::TAG_PK_ASCII.to_string());
    put("TAG_NULLIFIER_ASCII", tari_core::chain_storage::poseidon2::TAG_NULLIFIER_ASCII.to_string());
    put("TAG_K_LEAF", String::from_utf8_lossy(phase1_math::k_tree::TAG_K_LEAF).into_owned());
    put("TAG_K_NODE", String::from_utf8_lossy(phase1_math::k_tree::TAG_K_NODE).into_owned());
    put("POSEIDON2_GOLDEN_SHA256", sha256_hex(POSEIDON2_GOLDEN));

    // ---- `mechanisms.md` section 2 values an argument leans on, read from the model (`S2_<symbol>`). They are CITED in register section 3, never
    // restated as rows: the definition site stays section 2, and an `S2_` name is a premise only. ----
    for (k, v) in [
        ("CITY_ID_BOUND", u128::from(phase1_math::CITY_ID_BOUND)),
        ("CITY_COUNT", phase1_math::CITY_COUNT as u128),
        ("MEDIAN_FLOOR_BYTES", phase1_math::MEDIAN_FLOOR_BYTES),
        ("BLOCK_CEILING_BYTES", phase1_math::BLOCK_CEILING_BYTES),
        ("M3_BLOCK_FLOOR_BYTES", phase1_math::M3_BLOCK_FLOOR_BYTES),
        ("TERM_SEAL_MAX_BYTES", phase1_math::TERM_SEAL_MAX_BYTES as u128),
        ("TERM_CHUNK_MAX_BYTES", phase1_math::TERM_CHUNK_MAX_BYTES as u128),
        ("TERM_MAX_CHUNKS", u128::from(phase1_math::TERM_MAX_CHUNKS)),
        ("TERM_SEAL_MAX_REVISIONS", u128::from(phase1_math::TERM_SEAL_MAX_REVISIONS)),
        ("TERM_CHUNKS_PER_BLOCK", phase1_math::TERM_CHUNKS_PER_BLOCK as u128),
        ("REKEY_BATCH_MAX_ENTRIES", phase1_math::REKEY_BATCH_MAX_ENTRIES as u128),
        ("REKEY_ITEM_MAX_BYTES", phase1_math::REKEY_ITEM_MAX_BYTES as u128),
        ("FOUNDATION_MAX_PAYMENTS_PER_BLOCK", phase1_math::FOUNDATION_MAX_PAYMENTS_PER_BLOCK as u128),
        ("MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK", phase1_math::MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK as u128),
        ("MAX_AWARDS_PER_BLOCK", phase1_math::MAX_AWARDS_PER_BLOCK as u128),
        ("BLOCKS_PER_EPOCH", u128::from(phase1_math::BLOCKS_PER_EPOCH)),
        ("BLOCKS_PER_YEAR", u128::from(phase1_math::BLOCKS_PER_YEAR)),
        ("REMOVAL_WINDOW_EPOCHS", u128::from(phase1_math::REMOVAL_WINDOW_EPOCHS)),
        ("DECISION_NOTICE_EPOCHS", u128::from(phase1_math::DECISION_NOTICE_EPOCHS)),
        ("DECISION_TERM_EPOCHS", u128::from(phase1_math::DECISION_TERM_EPOCHS)),
    ] {
        put(&format!("S2_{k}"), v.to_string());
    }

    // ---- the checkpoint rule's retirement deadline and the Monero facts the arguments lean on ----
    put("MONERO_SEED_EPOCH_BLOCKS", MONERO_SEED_EPOCH_BLOCKS.to_string());
    put("MONERO_SEED_LAG_BLOCKS", MONERO_SEED_LAG_BLOCKS.to_string());
    put("MONERO_BLOCK_TARGET_SECONDS", MONERO_BLOCK_TARGET_SECONDS.to_string());

    // ---- derived: arithmetic over the values above, so an argument names the DERIVED figure and it moves with its inputs ----
    let target = u128::from(AGC_TARGET_BLOCK_TIME);
    put("D_BLOCKS_PER_DAY", (86_400 / target).to_string());
    put("D_LWMA_SOLVE_TIME_CAP_SECONDS", (target * u128::from(LWMA_MAX_BLOCK_TIME_RATIO)).to_string());
    put("D_LWMA_WINDOW_SECONDS", (u128::from(AGC_DIFFICULTY_BLOCK_WINDOW) * target).to_string());
    put("D_ROOT_WINDOW_SECONDS", (u128::from(ROOT_WINDOW_LEN) * target).to_string());
    put("D_SEED_LIFETIME_BLOCKS_AT_TARGET", (MONERO_SEED_EPOCH_BLOCKS * MONERO_BLOCK_TARGET_SECONDS / target).to_string());
    put("D_SEED_LIFETIME_PLUS_LAG_BLOCKS_AT_TARGET", ((MONERO_SEED_EPOCH_BLOCKS + MONERO_SEED_LAG_BLOCKS) * MONERO_BLOCK_TARGET_SECONDS / target).to_string());
    put("D_CITY_ADDITION_HEADROOM", (u128::from(phase1_math::CITY_ID_BOUND) - phase1_math::CITY_COUNT as u128).to_string());
    put("D_TERM_ENTRIES_PER_CHUNK", ((phase1_math::TERM_CHUNK_MAX_BYTES as u128 - 12 - 8 * 32) / 13).to_string());
    put("D_TERM_ENTRY_CAPACITY", (u128::from(phase1_math::TERM_MAX_CHUNKS) * ((phase1_math::TERM_CHUNK_MAX_BYTES as u128 - 12 - 8 * 32) / 13)).to_string());
    // Stories 23.4 and 23.5: under 1-of-1 sets with the longest reason, both signatures hybrid.
    put(
        "D_REKEY_BATCH_BYTES_AT_MAX",
        (phase1_math::REKEY_BATCH_MAX_ENTRIES * tari_core::chain_storage::foundation::rekey::REKEY_ENTRY_WIRE +
            13 +
            phase1_math::REMOVAL_REASON_MAX_BYTES +
            tari_core::chain_storage::foundation::FOUNDATION_SIGNATURE_WIRE_BYTES +
            tari_core::chain_storage::foundation::rekey::FOUNDER_SIGNATURE_WIRE_BYTES)
            .to_string(),
    );
    // Story 17.18 (A13): what of a block's fee weight pays no fee, the largest header (outside it), and the penalty's price.
    put("D_UNPAID_BODY_BYTES", tari_core::blocks::agc_block::EMPTY_BODY_BYTES.to_string());
    put("D_MAX_AGC_HEADER_BYTES", tari_core::blocks::agc_block::MAX_AGC_HEADER_BYTES.to_string());
    put("D_WIDTH_PENALTY_IS_THE_FEE_PRICE", (phase1_math::WIDTH_PENALTY_C1 == phase1_math::FEE_PRICE_PER_BYTE).to_string());
    put("D_FOUNDATION_PAYMENTS_PER_EPOCH", (phase1_math::FOUNDATION_MAX_PAYMENTS_PER_BLOCK as u128 * u128::from(phase1_math::BLOCKS_PER_EPOCH)).to_string());
    put("D_FLOOR_PAYMENTS_PER_BLOCK_AT_CEILING", (phase1_math::BLOCK_CEILING_BYTES / PAIR_WIRE_LEN as u128).to_string());
    let payments = phase1_math::BLOCK_CEILING_BYTES / PAIR_WIRE_LEN as u128;
    let notes_per_year = payments * 2 * u128::from(phase1_math::BLOCKS_PER_YEAR);
    put("D_TREE_YEARS_AT_FULL_CEILING", ((1u128 << go_const(GO_PAYMENT_PARAMS, "TreeDepth")) / notes_per_year).to_string());
    put("D_MIN_DIFFICULTY_EQUALS_TENTH_OF_LAUNCH_WORK", (u128::from(AGC_MIN_DIFFICULTY_MAINNET) * 10 == u128::from(AGC_ASSUMED_LAUNCH_HASHRATE) * target).to_string());
    put("D_GO_PAYMENT2_DOMAIN_IS_POWER_OF_TWO", {
        let d = go_const(GO_PAYMENT2_PARAMS, "Powers") - 3;
        (d.is_power_of_two()).to_string()
    });
    put("D_GO_PAYMENT_DOMAIN_IS_POWER_OF_TWO", {
        let d = go_const(GO_PAYMENT_PARAMS, "Powers") - 3;
        (d.is_power_of_two()).to_string()
    });
    m
}

// ---------------------------------------------------------------------------------------------------------------------------------------
// Reading the register
// ---------------------------------------------------------------------------------------------------------------------------------------

/// The rows of the table under the `## <prefix>` heading: each row starting `| \`` is split into trimmed cells.
fn rows(register: &str, heading_prefix: &str) -> Vec<Vec<String>> {
    let mut inside = false;
    let mut out = Vec::new();
    for line in register.lines() {
        if let Some(h) = line.strip_prefix("## ") {
            inside = h.starts_with(heading_prefix);
            continue;
        }
        if inside && line.starts_with("| `") {
            out.push(line.trim().trim_matches('|').split('|').map(|c| c.trim().to_string()).collect());
        }
    }
    out
}

/// The rows of a section, each with at least `min_cells` cells (a short row is named, never an index panic).
fn checked_rows(register: &str, heading_prefix: &str, min_cells: usize) -> Vec<Vec<String>> {
    let r = rows(register, heading_prefix);
    for row in &r {
        assert!(row.len() >= min_cells, "register section {heading_prefix}row `{}` has {} cells, at least {min_cells} are needed: {row:?}", row.first().map_or("", String::as_str), row.len());
    }
    r
}

/// A map from key to second cell for a section whose keys must be unique; a repeated key is a problem, never a silent overwrite.
fn unique_map(rows: &[Vec<String>], section: &str, value: impl Fn(&[String]) -> String, problems: &mut Vec<String>) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    for r in rows {
        let k = untick(&r[0]);
        if m.insert(k.clone(), value(r)).is_some() {
            problems.push(format!("register section {section} lists `{k}` twice"));
        }
    }
    m
}

/// Judges lint hits against the accepted counts of section 6: a key accepted n times may be hit n times, so a copy of an accepted line is a finding.
fn judge_hits(hits: &[Hit], accepted: &BTreeMap<String, (usize, String)>) -> Vec<String> {
    let mut problems = Vec::new();
    let mut found: BTreeMap<String, usize> = BTreeMap::new();
    for h in hits {
        let key = hit_key(h);
        let n = found.entry(key.clone()).or_insert(0);
        *n += 1;
        let allowed = accepted.get(&key).map_or(0, |(c, _)| *c);
        if *n > allowed {
            problems.push(format!("{}:{}: {} in `{}` (occurrence {} of this line in the file, {allowed} accepted)", h.file, h.line, h.kind, h.text, *n));
        }
    }
    for (k, (count, why)) in accepted {
        let n = found.get(k).copied().unwrap_or(0);
        if n < *count {
            problems.push(format!("register section 6 accepts `{k}` {count} time(s) ({why}) and the lint finds it {n}: remove a row"));
        }
        if !(why.contains("DW-") || why.contains("outside consensus")) {
            problems.push(format!("register section 6 row `{k}` has neither a DW id nor the words `outside consensus`"));
        }
    }
    problems
}

fn untick(cell: &str) -> String {
    cell.trim().trim_matches('`').to_string()
}

fn ticked(cell: &str) -> Vec<String> {
    cell.split('`').enumerate().filter(|(i, s)| i % 2 == 1 && !s.is_empty()).map(|(_, s)| s.to_string()).collect()
}

fn pub_const_names(src: &str) -> Vec<String> {
    src.lines()
        .filter_map(|l| l.trim_start().strip_prefix("pub const "))
        .filter_map(|rest| rest.split(':').next().map(|n| n.trim().to_string()))
        .filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))
        .collect()
}

const CLASSES: &[&str] = &["consensus", "local-policy", "inert", "circuit", "derived", "external"];

// ---------------------------------------------------------------------------------------------------------------------------------------
// Story 17.24: every `consensus` row has a genesis manifest line that carries it
// ---------------------------------------------------------------------------------------------------------------------------------------

/// Where a row is carried: in every network's manifest, or only where the row's own name says it applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Carried {
    /// In all three manifests: the row is not about one network.
    Everywhere,
    /// A row named for MainNet, TestNet or LocalNet: in that network's manifest.
    On(Network),
}

impl Carried {
    fn networks(self) -> Vec<Network> {
        match self {
            Carried::Everywhere => NETS.iter().map(|(_, n)| *n).collect(),
            Carried::On(n) => vec![n],
        }
    }

    /// The only scope a row of this name may have, so that a table entry cannot narrow where a row is checked.
    fn required_for(row: &str) -> Carried {
        // Story 6.7a (D-921 (c)): the three key tables are one per network, each carried by its own manifest alone.
        if row == "CITY_KEYS_SHA256" {
            Carried::On(Network::MainNet)
        } else if row == "CITY_KEYS_TESTNET_SHA256" {
            Carried::On(Network::TestNet)
        } else if row == "CITY_KEYS_LOCALNET_SHA256" || row.ends_with("_LOCALNET") {
            Carried::On(Network::LocalNet)
        } else if row.ends_with("_MAINNET") {
            Carried::On(Network::MainNet)
        } else if row.ends_with("_TESTNET") {
            Carried::On(Network::TestNet)
        } else {
            Carried::Everywhere
        }
    }
}

/// `(register row, manifest line, scope)`.
type Carrier = (&'static str, &'static str, Carried);

/// **The one table (Story 17.24):** for every row of class `consensus` of register section 2, the manifest line that carries it. A
/// `constant.*` line was added by the story; any other line carried the same compiled constant already. A row carried by a digest names
/// the bytes the digest covers: `GENESIS_VK` and `GENESIS_VK_TWO_INPUT` are the compiled-in key bytes, and `CITY_KEYS_SHA256`,
/// `CITY_KEYS_TESTNET_SHA256` and `CITY_KEYS_LOCALNET_SHA256` are the digests of `Resources/city-signing-keys.bin`, `-testnet.bin` and `-localnet.bin`.
const CARRIERS: &[Carrier] = {
    use Carried::{Everywhere, On};
    const MAIN: Carried = On(Network::MainNet);
    const TEST: Carried = On(Network::TestNet);
    const LOCAL: Carried = On(Network::LocalNet);
    &[
        ("AGC_ASSUMED_LAUNCH_HASHRATE", "constant.AGC_ASSUMED_LAUNCH_HASHRATE", Everywhere),
        ("AGC_BLOCKS_PER_EPOCH_LOCALNET", "network.agc_blocks_per_epoch", LOCAL),
        ("AGC_BLOCKS_PER_EPOCH_MAINNET", "network.agc_blocks_per_epoch", MAIN),
        ("AGC_BLOCKS_PER_EPOCH_TESTNET", "network.agc_blocks_per_epoch", TEST),
        ("AGC_CHECKPOINT_RETIREMENT_H_LOCALNET", "founder_checkpoint.retirement_h", LOCAL),
        ("AGC_CHECKPOINT_RETIREMENT_H_MAINNET", "founder_checkpoint.retirement_h", MAIN),
        ("AGC_CHECKPOINT_RETIREMENT_H_TESTNET", "founder_checkpoint.retirement_h", TEST),
        ("AGC_COINBASE_MATURITY_LOCALNET", "network.agc_coinbase_maturity", LOCAL),
        ("AGC_COINBASE_MATURITY_MAINNET", "network.agc_coinbase_maturity", MAIN),
        ("AGC_COINBASE_MATURITY_TESTNET", "network.agc_coinbase_maturity", TEST),
        ("AGC_DIFFICULTY_BLOCK_WINDOW", "constant.AGC_DIFFICULTY_BLOCK_WINDOW", Everywhere),
        ("AGC_DIFFICULTY_RISE_CAP_PERMILLE", "constant.AGC_DIFFICULTY_RISE_CAP_PERMILLE", Everywhere),
        ("AGC_FIRST_RELEASE_DEPTH_LOCALNET", "network.agc_first_release_depth", LOCAL),
        ("AGC_FIRST_RELEASE_DEPTH_MAINNET", "network.agc_first_release_depth", MAIN),
        ("AGC_FIRST_RELEASE_DEPTH_TESTNET", "network.agc_first_release_depth", TEST),
        ("AGC_MAIN_CURVE_TOTAL", "constant.AGC_MAIN_CURVE_TOTAL", Everywhere),
        // MainNet's floor: the MainNet manifest's difficulty floor line.
        ("AGC_MIN_DIFFICULTY_MAINNET", "constant.min_difficulty", MAIN),
        ("AGC_TARGET_BLOCK_TIME", "emission.target_block_time_seconds", Everywhere),
        ("BN254_FR_MODULUS_BE", "constant.BN254_FR_MODULUS_BE", Everywhere),
        ("CHECKPOINT_DOMAIN", "constant.CHECKPOINT_DOMAIN", Everywhere),
        ("CHECKPOINT_SIGNATURE_WIRE_BYTES", "constant.CHECKPOINT_SIGNATURE_WIRE_BYTES", Everywhere),
        ("CHECKPOINT_WIRE_HEADER_BYTES", "constant.CHECKPOINT_WIRE_HEADER_BYTES", Everywhere),
        ("CITY_KEYS_LOCALNET_SHA256", "artifact.city_keys.sha256", LOCAL),
        ("CITY_KEYS_SHA256", "artifact.city_keys.sha256", MAIN),
        ("CITY_KEYS_TESTNET_SHA256", "artifact.city_keys.sha256", TEST),
        ("CITY_KEY_BYTES", "constant.CITY_KEY_BYTES", Everywhere),
        ("CITY_SIGNATURE_BYTES", "constant.CITY_SIGNATURE_BYTES", Everywhere),
        ("HYBRID_CONTEXT", "constant.HYBRID_CONTEXT", Everywhere),
        ("HYBRID_SLH_DSA_PARAMETER_SET", "constant.HYBRID_SLH_DSA_PARAMETER_SET", Everywhere),
        ("CT_LEN", "note_encryption.ct_len", Everywhere),
        ("FOUNDER_CHECKPOINT_KEYS_LOCALNET", "founder_checkpoint.keys", LOCAL),
        ("FOUNDER_CHECKPOINT_KEYS_MAINNET", "founder_checkpoint.keys", MAIN),
        ("FOUNDER_CHECKPOINT_KEYS_TESTNET", "founder_checkpoint.keys", TEST),
        ("FOUNDER_CHECKPOINT_THRESHOLD", "founder_checkpoint.threshold", Everywhere),
        ("FOUNDER_COMPILED_CHECKPOINTS_LOCALNET", "constant.FOUNDER_COMPILED_CHECKPOINTS", LOCAL),
        ("FOUNDER_COMPILED_CHECKPOINTS_MAINNET", "constant.FOUNDER_COMPILED_CHECKPOINTS", MAIN),
        ("FOUNDER_COMPILED_CHECKPOINTS_TESTNET", "constant.FOUNDER_COMPILED_CHECKPOINTS", TEST),
        ("GENESIS_VK", "artifact.verification_key.sha256", Everywhere),
        ("GENESIS_VK_SHA256", "artifact.verification_key.sha256", Everywhere),
        ("GENESIS_VK_TWO_INPUT", "artifact.verification_key_two_input.sha256", Everywhere),
        ("GENESIS_VK_TWO_INPUT_SHA256", "artifact.verification_key_two_input.sha256", Everywhere),
        ("K1_KEY_BYTES", "constant.K1_KEY_BYTES", Everywhere),
        ("K1_SIGNATURE_BYTES", "constant.K1_SIGNATURE_BYTES", Everywhere),
        ("LABEL_TWO_INPUT_TRANSACTION", "constant.LABEL_TWO_INPUT_TRANSACTION", Everywhere),
        ("MAX_BRANCH_BYTES", "constant.MAX_BRANCH_BYTES", Everywhere),
        ("MAX_BRANCH_LEN", "constant.MAX_BRANCH_LEN", Everywhere),
        ("MAX_CHECKPOINT_SIGNATURES", "constant.MAX_CHECKPOINT_SIGNATURES", Everywhere),
        ("MAX_CHECKPOINT_WIRE_BYTES", "constant.MAX_CHECKPOINT_WIRE_BYTES", Everywhere),
        ("MAX_MONERO_COINBASE_PREFIX_SIZE", "constant.MAX_MONERO_COINBASE_PREFIX_SIZE", Everywhere),
        ("MAX_PENDING_CHECKPOINTS", "constant.MAX_PENDING_CHECKPOINTS", Everywhere),
        ("MAX_REWIND_DEPTH", "mechanisms.MAX_REWIND_DEPTH", Everywhere),
        ("PAIR_FIRST_WIRE_LEN", "constant.PAIR_FIRST_WIRE_LEN", Everywhere),
        ("PAIR_STATEMENT_LEN", "constant.PAIR_STATEMENT_LEN", Everywhere),
        ("PAIR_TAG_LEN", "constant.PAIR_TAG_LEN", Everywhere),
        ("PAIR_TRAILER_LEN", "constant.PAIR_TRAILER_LEN", Everywhere),
        ("PAIR_TWO_INPUT_FIRST_WIRE_LEN", "constant.PAIR_TWO_INPUT_FIRST_WIRE_LEN", Everywhere),
        ("PAIR_TWO_INPUT_STATEMENT_LEN", "constant.PAIR_TWO_INPUT_STATEMENT_LEN", Everywhere),
        ("PAIR_TWO_INPUT_WIRE_LEN", "constant.PAIR_TWO_INPUT_WIRE_LEN", Everywhere),
        ("PAIR_WIRE_LEN", "constant.PAIR_WIRE_LEN", Everywhere),
        ("POW_BACKOFF_DISABLED", "constant.POW_BACKOFF_DISABLED", Everywhere),
        ("PROOF_LEN", "payment.proof_len", Everywhere),
        ("REKEY_FOUNDER_SIGNATURES", "constant.REKEY_FOUNDER_SIGNATURES", Everywhere),
        ("ROOT_WINDOW_LEN", "constant.ROOT_WINDOW_LEN", Everywhere),
        ("ROSTER_SIZE", "roster.live_size", Everywhere),
        ("WORK_PARITY_PERCENT", "constant.WORK_PARITY_PERCENT", Everywhere),
        ("aux_chain_merkle_proof_depth_binding", "kat.aux.slot", Everywhere),
        ("blockchain_version", "constant.blockchain_version", Everywhere),
        ("derive_monero_coinbase_hasher", "kat.merge.header", Everywhere),
        ("difficulty_block_window", "constant.difficulty_block_window", Everywhere),
        ("effective_from_height", "constant.effective_from_height", Everywhere),
        ("future_time_limit", "constant.future_time_limit", Everywhere),
        ("max_difficulty", "constant.max_difficulty", Everywhere),
        ("max_extra_field_size", "constant.max_extra_field_size", Everywhere),
        ("max_randomx_seed_height", "constant.max_randomx_seed_height", Everywhere),
        ("median_timestamp_count", "constant.median_timestamp_count", Everywhere),
        ("min_difficulty", "constant.min_difficulty", Everywhere),
        ("pow_backoff_cap", "constant.pow_backoff_cap", Everywhere),
        ("pow_variant", "constant.pow_variant", Everywhere),
        ("pre_mine_value", "constant.pre_mine_value", Everywhere),
        ("proof_of_work", "constant.proof_of_work", Everywhere),
        // Story 19.2c (D-905 question 4): the Monero version that names RandomX v2, a field of the entry (`none` at genesis on every network).
        ("randomx_v2_first_major_version", "constant.randomx_v2_first_major_version", Everywhere),
        ("strict_merkle_tree_parameter_decoding", "kat.aux.params", Everywhere),
        ("target_time", "constant.target_time", Everywhere),
        ("valid_blockchain_version_range", "constant.valid_blockchain_version_range", Everywhere),
    ]
};

/// The value of a [`per_net`] token for one network.
fn token_for(token: &str, network: Network) -> Option<String> {
    if !token.starts_with("main=") {
        return Some(token.to_string());
    }
    let (name, _) = NETS.iter().find(|(_, n)| *n == network)?;
    token.split(',').find_map(|p| p.strip_prefix(name).and_then(|r| r.strip_prefix('='))).map(str::to_string)
}

/// Story 26.9: rows nothing reads as a value. Each is carried by the known answer of the behaviour it names, so its line is a hash
/// and there is no value to compare; `story_19_9` still pins the flags themselves.
const BEHAVIOUR_ROWS: [&str; 3] =
    ["aux_chain_merkle_proof_depth_binding", "derive_monero_coinbase_hasher", "strict_merkle_tree_parameter_decoding"];

/// What the manifest line of `network` must say for `row`, from the code. A scalar is the register test's own reading ([`code_values`]). A row
/// the register shows shortened (a key set, a list, the key bytes) or as `structure` is rendered here, independently of the manifest's code.
fn expected_carried(row: &str, network: Network, code: &BTreeMap<String, String>) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    use tari_core::validation::payment as pay;
    use tari_transaction_components::consensus::consensus_constants as cc;
    let keys = |k: &[[u8; 64]]| if k.is_empty() { "none".to_string() } else { k.iter().map(|k| hex(k)).collect::<Vec<_>>().join(",") };
    let checkpoints = |c: &[(u64, [u8; 32])]| {
        let sorted: BTreeSet<(u64, [u8; 32])> = c.iter().copied().collect();
        if sorted.is_empty() {
            "none".to_string()
        } else {
            sorted.iter().map(|(height, hash)| format!("{height}:{}", hex(hash))).collect::<Vec<_>>().join(",")
        }
    };
    let constants = || serde_json::to_value(ConsensusConstants::for_network_at_height(network, 0)).expect("constants serialise");
    Ok(match row {
        "FOUNDER_CHECKPOINT_KEYS_MAINNET" => keys(cc::FOUNDER_CHECKPOINT_KEYS_MAINNET),
        "FOUNDER_CHECKPOINT_KEYS_TESTNET" => keys(cc::FOUNDER_CHECKPOINT_KEYS_TESTNET),
        "FOUNDER_CHECKPOINT_KEYS_LOCALNET" => keys(cc::FOUNDER_CHECKPOINT_KEYS_LOCALNET),
        "FOUNDER_COMPILED_CHECKPOINTS_MAINNET" => checkpoints(cc::FOUNDER_COMPILED_CHECKPOINTS_MAINNET),
        "FOUNDER_COMPILED_CHECKPOINTS_TESTNET" => checkpoints(cc::FOUNDER_COMPILED_CHECKPOINTS_TESTNET),
        "FOUNDER_COMPILED_CHECKPOINTS_LOCALNET" => checkpoints(cc::FOUNDER_COMPILED_CHECKPOINTS_LOCALNET),
        "GENESIS_VK" => hex(&Sha256::digest(pay::GENESIS_VK)),
        "GENESIS_VK_TWO_INPUT" => hex(&Sha256::digest(pay::GENESIS_VK_TWO_INPUT)),
        "proof_of_work" => {
            let value = constants();
            let map = value["proof_of_work"].as_object().ok_or("proof_of_work is not a map")?;
            let sorted: BTreeMap<&String, &serde_json::Value> = map.iter().collect();
            let mut rows = Vec::new();
            for (algo, fields) in sorted {
                // Every field the struct has, by name: a new one is in this rendering and not in the manifest's, which fails.
                let fields: BTreeMap<&String, &serde_json::Value> = fields.as_object().ok_or("an algorithm row is not a struct")?.iter().collect();
                let fields: Vec<String> = fields.into_iter().map(|(k, v)| format!("{k}={}", json_scalar(v))).collect();
                rows.push(format!("{algo}{{{}}}", fields.join(",")));
            }
            rows.join(";")
        },
        "valid_blockchain_version_range" => {
            let value = constants();
            let range = &value["valid_blockchain_version_range"];
            match (range["start"].as_u64(), range["end"].as_u64()) {
                (Some(start), Some(end)) => format!("{start}..={end}"),
                _ => return Err(format!("valid_blockchain_version_range is not a range: {range}")),
            }
        },
        _ => {
            let token = code.get(row).ok_or_else(|| format!("`{row}`: the code exposes no value for this row"))?;
            let v = token_for(token, network).ok_or_else(|| format!("`{row}`: no value for {network} in `{token}`"))?;
            if v == "structure" {
                return Err(format!("`{row}` is a structure with no canonical rendering in `expected_carried`"));
            }
            v
        },
    })
}

/// A `consensus` row of the `ConsensusConstants` struct that a later, height-activated entry holds at another value depends on height, so one
/// manifest line cannot carry it. `effective_from_height` is the entry's own start and differs by construction. A rendered finding per row.
fn height_dependent_rows(consensus: &BTreeSet<String>) -> Vec<String> {
    let mut problems = Vec::new();
    for (_, network) in NETS {
        let at_genesis = serde_json::to_value(ConsensusConstants::for_network_at_height(network, 0)).expect("constants serialise");
        for entry in ConsensusConstants::for_network(network) {
            let height = entry.effective_from_height();
            let entry = serde_json::to_value(entry).expect("constants serialise");
            for (field, value) in entry.as_object().expect("an object") {
                if field != "effective_from_height" && consensus.contains(field) && *value != at_genesis[field.as_str()] {
                    problems.push(format!("`{field}` depends on height on {network} (the entry from height {height} differs from the genesis entry): one manifest line cannot carry it"));
                }
            }
        }
    }
    problems
}

/// Whether `line` is the `constant.*` line named for `row`. The two exceptions share one line by design: MainNet's difficulty floor, and the
/// per-network checkpoint lists under their network-free name.
fn is_own_constant_line(row: &str, line: &str) -> bool {
    match row {
        "AGC_MIN_DIFFICULTY_MAINNET" => line == "constant.min_difficulty",
        _ if row.starts_with("FOUNDER_COMPILED_CHECKPOINTS_") => line == "constant.FOUNDER_COMPILED_CHECKPOINTS",
        _ => line.strip_prefix("constant.") == Some(row),
    }
}

/// The only pairs of rows that one line carries, each pair being one compiled value under two names.
const SHARED_LINES: [[&str; 2]; 3] = [
    ["GENESIS_VK", "GENESIS_VK_SHA256"],
    ["GENESIS_VK_TWO_INPUT", "GENESIS_VK_TWO_INPUT_SHA256"],
    ["AGC_MIN_DIFFICULTY_MAINNET", "min_difficulty"],
];

/// Every way `register`, the carrier table, the manifests and the code can part. Pure over its inputs, so a fixture is judged like the real thing.
fn coverage_problems(register: &str, carriers: &[Carrier], manifests: &[(Network, Inputs)], code: &BTreeMap<String, String>) -> Vec<String> {
    let consensus: BTreeSet<String> =
        checked_rows(register, "2. ", 2).iter().filter(|r| untick(&r[1]) == "consensus").map(|r| untick(&r[0])).collect();
    let manifest = |network: Network| &manifests.iter().find(|(n, _)| *n == network).expect("a manifest of each network").1;
    let mut problems = height_dependent_rows(&consensus);
    let mut tabled = BTreeSet::new();
    for (i, (row, line, scope)) in carriers.iter().enumerate() {
        if !tabled.insert(*row) {
            problems.push(format!("the carrier table lists `{row}` twice"));
        }
        if !consensus.contains(*row) {
            problems.push(format!("the carrier table names `{row}`, which is not a `consensus` row of register section 2"));
            continue;
        }
        if *scope != Carried::required_for(row) {
            problems.push(format!("`{row}`: the carrier table checks it as {scope:?}; a row of this name is checked as {:?}", Carried::required_for(row)));
        }
        // A `constant.*` line is named for its row, so an entry cannot lean on another row's line that happens to hold the same value.
        if line.starts_with("constant.") && !is_own_constant_line(row, line) {
            problems.push(format!("`{row}`: `{line}` is another row's line; a `constant.*` carrier is `constant.{row}`"));
        }
        // A new row cannot lean on a line that is already another row's, whatever value that line holds.
        for (other, _, theirs) in carriers[..i].iter().filter(|(other, l, _)| l == line && consensus.contains(*other)) {
            let named_pair = SHARED_LINES.iter().any(|p| p.contains(row) && p.contains(other));
            if !named_pair && scope.networks().iter().any(|n| theirs.networks().contains(n)) {
                problems.push(format!("`{row}`: `{line}` already carries `{other}`; two rows share a line only as a pair of SHARED_LINES"));
            }
        }
        for network in scope.networks() {
            let Some(carried) = manifest(network).get(line) else {
                problems.push(format!("`{row}`: the {network} manifest has no line `{line}`"));
                continue;
            };
            if BEHAVIOUR_ROWS.contains(row) && line.starts_with("kat.") && carried.len() == 64 {
                continue;
            }
            match expected_carried(row, network, code) {
                Err(why) => problems.push(why),
                Ok(want) if want != carried => {
                    problems.push(format!("`{row}`: the {network} manifest's `{line}` says `{carried}`, the code says `{want}`"));
                },
                Ok(_) => {},
            }
        }
    }
    for row in &consensus {
        if !tabled.contains(row.as_str()) {
            problems.push(format!("`{row}` is a `consensus` row of the register with no genesis manifest carrier"));
        }
    }
    // Closed the other way: a `constant.*` line no table entry reads on that network is checked by nothing. The lines of `rule_inputs` have
    // no register row: `story_26_2_every_value_entry_has_its_line_and_every_rule_line_its_entry` holds them.
    let rule_lines: BTreeSet<String> = rule_inputs().iter().map(|(name, _)| format!("constant.{name}")).collect();
    for (network, inputs) in manifests {
        for name in inputs.names() {
            if name.starts_with("constant.") && !rule_lines.contains(&name) && !carriers.iter().any(|(_, line, scope)| *line == name && scope.networks().contains(network)) {
                problems.push(format!("the {network} manifest's `{name}` carries no row of the carrier table"));
            }
        }
    }
    problems
}

/// C1 and C2: every `consensus` row has a carrier whose value equals the code's, on all three networks; a row with none, a table entry naming
/// no row or no line, and a value that is not the code's each fail by name (judged on fixtures, so the failures are seen to happen).
#[test]
fn story_17_24_every_consensus_row_has_a_manifest_carrier_equal_to_the_code() {
    let code = code_values();
    let manifests: Vec<(Network, Inputs)> = NETS.iter().map(|(_, n)| (*n, Inputs::for_network(*n))).collect();
    let problems = coverage_problems(REGISTER, CARRIERS, &manifests, &code);
    assert!(problems.is_empty(), "the genesis manifest does not carry the register:\n  {}", problems.join("\n  "));

    let one = |problems: Vec<String>, needle: &str| {
        assert!(!problems.is_empty() && problems.iter().all(|p| p.contains(needle)), "expected only findings naming {needle}: {problems:?}");
    };
    // C2: a `consensus` row added to the register with no carrier.
    let fixture = REGISTER.replacen("\n| `AGC_TARGET_BLOCK_TIME` |", "\n| `A_NEW_RULE` | consensus | `1` | n | - | fixture | none |\n| `AGC_TARGET_BLOCK_TIME` |", 1);
    assert_ne!(fixture, REGISTER, "the fixture must add its row");
    one(coverage_problems(&fixture, CARRIERS, &manifests, &code), "A_NEW_RULE");
    // A table entry that names no row.
    let mut table = CARRIERS.to_vec();
    table.push(("NO_SUCH_ROW", "constant.ROOT_WINDOW_LEN", Carried::Everywhere));
    one(coverage_problems(REGISTER, &table, &manifests, &code), "NO_SUCH_ROW");
    // A table entry that names no line (the row's real line then carries nothing).
    let table: Vec<Carrier> =
        CARRIERS.iter().map(|c| if c.0 == "ROOT_WINDOW_LEN" { (c.0, "constant.no_such_line", c.2) } else { *c }).collect();
    let problems = coverage_problems(REGISTER, &table, &manifests, &code);
    assert!(problems.iter().any(|p| p.contains("has no line `constant.no_such_line`")), "{problems:?}");
    assert!(problems.iter().any(|p| p.contains("`constant.ROOT_WINDOW_LEN` carries no row")), "{problems:?}");
    // A carried value that is not the code's.
    let mut moved = code.clone();
    moved.insert("ROOT_WINDOW_LEN".to_string(), "201".to_string());
    one(coverage_problems(REGISTER, CARRIERS, &manifests, &moved), "ROOT_WINDOW_LEN");
    // A table entry that checks a row on fewer networks than its name allows.
    let table: Vec<Carrier> =
        CARRIERS.iter().map(|c| if c.0 == "K1_KEY_BYTES" { (c.0, c.1, Carried::On(Network::MainNet)) } else { *c }).collect();
    one(coverage_problems(REGISTER, &table, &manifests, &code), "K1_KEY_BYTES");
    // A table entry that leans on another row's line of the same value (both difficulty windows are 90).
    let table: Vec<Carrier> = CARRIERS
        .iter()
        .map(|c| if c.0 == "AGC_DIFFICULTY_BLOCK_WINDOW" { (c.0, "constant.difficulty_block_window", c.2) } else { *c })
        .collect();
    let problems = coverage_problems(REGISTER, &table, &manifests, &code);
    assert!(problems.iter().any(|p| p.contains("is another row's line")), "{problems:?}");
    // The same with a line that is not `constant.*`: both MainNet depths are 1,440, so only the sharing rule sees it.
    let table: Vec<Carrier> = CARRIERS
        .iter()
        .map(|c| if c.0 == "AGC_FIRST_RELEASE_DEPTH_MAINNET" { (c.0, "network.agc_coinbase_maturity", c.2) } else { *c })
        .collect();
    one(coverage_problems(REGISTER, &table, &manifests, &code), "already carries `AGC_COINBASE_MATURITY_MAINNET`");
    // A field that does differ at a later height is reported: MainNet's later entries move `coinbase_min_maturity`.
    let problems = height_dependent_rows(&BTreeSet::from(["coinbase_min_maturity".to_string()]));
    assert!(!problems.is_empty() && problems.iter().all(|p| p.contains("`coinbase_min_maturity` depends on height")), "{problems:?}");
}

// ---------------------------------------------------------------------------------------------------------------------------------------
// The lint: no float and no unordered iteration in the consensus directories (AGC-28's pass)
// ---------------------------------------------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
struct Hit {
    file: String,
    line: usize,
    kind: &'static str,
    text: String,
}

/// The source with every string literal, character literal, line comment and block comment blanked out, one entry per source line (a string
/// that spans lines is blanked on each, so prose in a multi-line literal is never a finding).
fn strip_source(src: &str) -> Vec<String> {
    let c: Vec<char> = src.chars().collect();
    let mut lines = Vec::new();
    let mut cur = String::new();
    let mut i = 0;
    let mut block = 0usize;
    let mut in_str = false;
    let mut raw: Option<usize> = None;
    while i < c.len() {
        let ch = c[i];
        if ch == '\n' {
            lines.push(std::mem::take(&mut cur));
            i += 1;
            continue;
        }
        if block > 0 {
            if ch == '*' && c.get(i + 1) == Some(&'/') {
                block -= 1;
                i += 2;
            } else if ch == '/' && c.get(i + 1) == Some(&'*') {
                block += 1;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if let Some(h) = raw {
            if ch == '"' && (0..h).all(|k| c.get(i + 1 + k) == Some(&'#')) {
                raw = None;
                i += 1 + h;
            } else {
                i += 1;
            }
            continue;
        }
        if in_str {
            if ch == '\\' {
                if c.get(i + 1) == Some(&'\n') {
                    i += 1; // the newline is handled at the top of the loop
                } else {
                    i += 2;
                }
            } else {
                if ch == '"' {
                    in_str = false;
                }
                i += 1;
            }
            continue;
        }
        if ch == '/' && c.get(i + 1) == Some(&'/') {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if ch == '/' && c.get(i + 1) == Some(&'*') {
            block = 1;
            i += 2;
            continue;
        }
        let prev_word = cur.chars().next_back().is_some_and(is_word);
        if (ch == 'r' || (ch == 'b' && c.get(i + 1) == Some(&'r'))) && !prev_word {
            let mut k = i + usize::from(ch == 'b') + 1;
            let mut h = 0;
            while c.get(k) == Some(&'#') {
                h += 1;
                k += 1;
            }
            if c.get(k) == Some(&'"') {
                raw = Some(h);
                i = k + 1;
                continue;
            }
        }
        if ch == '"' {
            in_str = true;
            i += 1;
            continue;
        }
        if ch == '\'' {
            if c.get(i + 1) == Some(&'\\') {
                let mut k = i + 2;
                while k < c.len() && c[k] != '\'' && c[k] != '\n' {
                    k += 1;
                }
                i = k + 1;
                continue;
            }
            if c.get(i + 2) == Some(&'\'') && c.get(i + 1) != Some(&'\n') {
                i += 3;
                continue;
            }
        }
        cur.push(ch);
        i += 1;
    }
    lines.push(cur);
    lines
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn has_word(hay: &str, word: &str) -> bool {
    let mut start = 0;
    while let Some(p) = hay[start..].find(word) {
        let a = start + p;
        let b = a + word.len();
        let before = hay[..a].chars().next_back().is_none_or(|c| !is_word(c));
        let after = hay[b..].chars().next().is_none_or(|c| !is_word(c));
        if before && after {
            return true;
        }
        start = b;
    }
    false
}

/// A float literal such as `1.5` or `0.995` (digits, a dot, digits; not a tuple index or a range).
fn has_float_literal(code: &str) -> bool {
    let c: Vec<char> = code.chars().collect();
    for i in 1..c.len().saturating_sub(1) {
        if c[i] == '.' && c[i - 1].is_ascii_digit() && c[i + 1].is_ascii_digit() {
            let mut j = i - 1;
            while j > 0 && c[j - 1].is_ascii_digit() {
                j -= 1;
            }
            let before = if j == 0 { None } else { Some(c[j - 1]) };
            if before.is_none_or(|b| !is_word(b) && b != '.') {
                return true;
            }
        }
    }
    false
}

/// Updates `names` (the identifiers currently known to be a `HashMap` or `HashSet`) from one line of code: a field, a parameter or a `let` that
/// names a hash type adds the identifier, and a `let` that binds it to anything else takes it off again (the same name is often reused).
fn track_hash_names(l: &str, names: &mut BTreeSet<String>) {
    let mut declared_hash = BTreeSet::new();
    for ty in ["HashMap", "HashSet"] {
        let mut search = 0;
        while let Some(p) = l[search..].find(ty) {
            let at = search + p;
            let before = l[..at].trim_end_matches("std::collections::").trim_end_matches("collections::").trim_end();
            let mut b = before.trim_end_matches(|c: char| c == '&' || c == ' ');
            if let Some(x) = b.strip_suffix("mut") {
                b = x.trim_end_matches(|c: char| c == '&' || c == ' ');
            }
            if let Some(x) = b.strip_suffix(':') {
                let name: String = x.trim_end().chars().rev().take_while(|c| is_word(*c)).collect::<Vec<_>>().into_iter().rev().collect();
                if !name.is_empty() {
                    declared_hash.insert(name);
                }
            }
            search = at + ty.len();
        }
    }
    if let Some(p) = l.find("let ") {
        let rest = l[p + 4..].trim_start().trim_start_matches("mut ");
        let name: String = rest.chars().take_while(|c| is_word(*c)).collect();
        if !name.is_empty() {
            if l[p..].contains("HashMap") || l[p..].contains("HashSet") {
                declared_hash.insert(name);
            } else {
                names.remove(&name);
            }
        }
    }
    names.extend(declared_hash);
}

const ITER_CALLS: &[&str] = &[".iter()", ".iter_mut()", ".keys()", ".values()", ".values_mut()", ".into_iter()", ".drain()", ".into_keys()", ".into_values()"];

/// Findings of one file's non-test source. Pure: a planted source is judged the same as a real one (R5).
/// ⚠️ A heuristic, not a type checker: it follows names within one file, so it can miss an iteration reached through a function's return value
/// or a struct passed by another name. It catches the shapes a consensus author writes first (`for x in &map`, `map.iter()`, `self.map.values()`).
fn lint_source(file: &str, src: &str) -> Vec<Hit> {
    let original: Vec<&str> = src.lines().collect();
    let stripped = strip_source(src);
    let mut hits = Vec::new();
    let mut names: BTreeSet<String> = BTreeSet::new();
    let mut i = 0;
    while i < original.len() && i < stripped.len() {
        let t = original[i].trim_start();
        if t.starts_with("#[cfg(test)]") {
            // a `#[cfg(test)] mod ...` is skipped as a whole; a cfg(test) item (a `use`) is one line
            let mut j = i + 1;
            while j < original.len() && original[j].trim_start().starts_with("#[") {
                j += 1;
            }
            let next = original.get(j).map_or("", |l| l.trim_start());
            if next.starts_with("mod ") || next.starts_with("pub mod ") || next.starts_with("pub(crate) mod ") {
                // skip the whole module by its braces (production code after it is still judged); `mod tests;` is one line
                let mut depth = 0i64;
                let mut opened = false;
                let mut k = j;
                while k < stripped.len() {
                    for ch in stripped[k].chars() {
                        if ch == '{' {
                            depth += 1;
                            opened = true;
                        } else if ch == '}' {
                            depth -= 1;
                        }
                    }
                    if (opened && depth <= 0) || (!opened && stripped[k].trim_end().ends_with(';')) {
                        break;
                    }
                    k += 1;
                }
                i = k + 1;
                continue;
            }
            i = j + 1;
            continue;
        }
        let c = &stripped[i];
        track_hash_names(c, &mut names);
        if has_word(c, "f32") || has_word(c, "f64") || has_float_literal(c) {
            hits.push(Hit { file: file.to_string(), line: i + 1, kind: "float", text: original[i].trim().to_string() });
        }
        let mut iterated = false;
        for name in &names {
            for call in ITER_CALLS {
                if c.contains(&format!("{name}{call}")) {
                    iterated = true;
                }
            }
            if c.trim_start().starts_with("for ") {
                for p in [format!("in {name}"), format!("in &{name}"), format!("in &mut {name}"), format!("in self.{name}"), format!("in &self.{name}"), format!("in &mut self.{name}")] {
                    if let Some(pos) = c.find(&p) {
                        let after = c[pos + p.len()..].chars().next();
                        let before = c[..pos].chars().next_back();
                        if before.is_none_or(|b| !is_word(b)) && after.is_none_or(|a| !is_word(a) && a != '.' && a != '(') {
                            iterated = true;
                        }
                    }
                }
            }
        }
        if iterated {
            hits.push(Hit { file: file.to_string(), line: i + 1, kind: "unordered-iteration", text: original[i].trim().to_string() });
        }
        i += 1;
    }
    hits
}

/// A finding's stable name in register section 6: the file and a hash of the line's text, so a line that moves is the same finding.
fn hit_key(h: &Hit) -> String {
    format!("{}::{}", h.file, &sha256_hex(&h.text)[..12])
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().expect("repo root")
}

fn is_test_file(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    name == "tests.rs" || name.ends_with("_tests.rs") || name.starts_with("test_") || path.components().any(|c| c.as_os_str() == "tests")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())).filter_map(Result::ok).collect();
    entries.sort_by_key(fs::DirEntry::path);
    for e in entries {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == "bin") {
                continue; // a binary is a tool (the MVP replay, the key tools), never validation: see docs/consensus-paths.txt
            }
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") && !is_test_file(&p) {
            out.push(p);
        }
    }
}

fn path_list() -> Vec<String> {
    PATHS.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(str::to_string).collect()
}

fn lint_tree() -> Vec<Hit> {
    let root = repo_root();
    let mut hits = Vec::new();
    for d in path_list() {
        let mut files = Vec::new();
        rust_files(&root.join(&d), &mut files);
        for f in files {
            let rel = f.strip_prefix(&root).expect("under root").to_string_lossy().into_owned();
            let src = fs::read_to_string(&f).expect("readable");
            hits.extend(lint_source(&rel, &src));
        }
    }
    hits
}

// ---------------------------------------------------------------------------------------------------------------------------------------
// The tests
// ---------------------------------------------------------------------------------------------------------------------------------------

/// R0, R1 and R4: every constant is in the register and the register's value is the code's. A fresh constant with no row fails, naming it.
#[test]
fn every_consensus_constant_is_in_the_register_and_matches_the_code() {
    let code = code_values();
    let table = rows(REGISTER, "2. ");
    let mut register: BTreeMap<String, (String, String)> = BTreeMap::new();
    let mut problems = Vec::new();
    for r in &table {
        assert_eq!(r.len(), 7, "a constants row has seven cells (name, class, value, unit, at 60 s, derivation, coupled to): {r:?}");
        let name = untick(&r[0]);
        let class = untick(&r[1]);
        if !CLASSES.contains(&class.as_str()) {
            problems.push(format!("row `{name}` has the class `{class}`, not one of {CLASSES:?}"));
        }
        for (i, label) in [(3, "unit"), (4, "at 60 s"), (5, "derivation"), (6, "coupled to")] {
            if r[i].is_empty() {
                problems.push(format!("row `{name}` has an empty `{label}` cell"));
            }
        }
        if register.insert(name.clone(), (class, untick(&r[2]))).is_some() {
            problems.push(format!("row `{name}` is listed twice"));
        }
    }
    for (name, value) in &code {
        if name.starts_with("S2_") {
            continue; // a section 2 value an argument names: cited in register section 3, never a row here
        }
        match register.get(name) {
            None => problems.push(format!("`{name}` (code value `{value}`) has no row in docs/consensus-register.md section 2")),
            Some((_, v)) if v != value => problems.push(format!("`{name}`: the code says `{value}`, the register's row says `{v}`")),
            Some(_) => {},
        }
    }
    for name in register.keys() {
        if !code.contains_key(name) {
            problems.push(format!("row `{name}` names nothing the code holds (a stale row, or a name the test does not read)"));
        }
    }
    // R4: a `pub const` of a scanned file with no row, even where code_values has not been taught it.
    for (file, src) in SCANNED {
        for n in pub_const_names(src) {
            if !register.contains_key(&n) {
                problems.push(format!("`{n}` is a `pub const` of {file} and has no register row"));
            }
        }
    }
    assert!(problems.is_empty(), "the register and the code part:\n  {}", problems.join("\n  "));
}

/// Every `mechanisms.md` section 2 symbol is CITED (never redefined), with the Story 16.5 pin that covers it or the word UNCOVERED, and
/// every symbol the pin table holds is cited as covered.
#[test]
fn every_mechanisms_section_2_row_is_cited_with_its_pin_or_flagged_uncovered() {
    let mut symbols = BTreeSet::new();
    let mut inside = false;
    for line in MECHANISMS.lines() {
        if line.starts_with("## ") {
            inside = line.starts_with("## 2. ");
            continue;
        }
        if inside && line.starts_with("| `") {
            let first = line.trim_start_matches('|').split('|').next().unwrap_or("");
            for t in ticked(first) {
                symbols.insert(t.split('[').next().unwrap_or(&t).to_string());
            }
        }
    }
    assert!(symbols.len() >= 40, "section 2 parsed to {} symbols; the parser lost its table", symbols.len());
    // the symbols the pin table names: the third element of each `coupled()` row
    let mut pinned = BTreeSet::new();
    for line in COUPLING.lines() {
        let t = line.trim();
        if t.starts_with("(\"") && t.ends_with("\"),") {
            if let Some(last) = t.trim_end_matches("),").rsplit(", \"").next() {
                pinned.insert(last.trim_end_matches('"').to_string());
            }
        }
    }
    assert!(pinned.len() >= 25, "the pin table parsed to {} symbols", pinned.len());
    let mut problems = Vec::new();
    let cited = unique_map(&checked_rows(REGISTER, "3. ", 2), "3", |r| untick(&r[1]), &mut problems);
    for s in &symbols {
        match cited.get(s) {
            None => problems.push(format!("mechanisms.md section 2 `{s}` is not cited in register section 3")),
            Some(p) if p == "UNCOVERED" => {
                if pinned.contains(s) {
                    problems.push(format!("`{s}` is flagged UNCOVERED but constants_coupling.rs pins it"));
                }
            },
            Some(p) => {
                if !pinned.contains(s) {
                    problems.push(format!("`{s}` cites the pin `{p}` but constants_coupling.rs holds no row for it"));
                }
            },
        }
    }
    for s in cited.keys() {
        if !symbols.contains(s) {
            problems.push(format!("register section 3 cites `{s}`, which is not a section 2 symbol of mechanisms.md"));
        }
    }
    assert!(problems.is_empty(), "section 2 and the register's citations part:\n  {}", problems.join("\n  "));
}

/// R1, R2 and R3: each argument names its premises with the value it was reviewed at. A premise the code no longer holds at that value fails,
/// naming the argument. A change to a constant, its row and an argument's stamp in one commit is green: the review is the stamp.
#[test]
fn a_moved_premise_without_a_moved_review_stamp_fails() {
    let code = code_values();
    let table = rows(REGISTER, "4. ");
    assert!(table.len() >= 20, "the register holds {} arguments; Story 17.6 asks for about 25", table.len());
    let mut problems = Vec::new();
    let mut ids = BTreeSet::new();
    for r in &table {
        assert_eq!(r.len(), 5, "an argument row has five cells (id, status, sentence, premises, source): {r:?}");
        let id = untick(&r[0]);
        if !ids.insert(id.clone()) {
            problems.push(format!("{id} is listed twice"));
        }
        let status = untick(&r[1]);
        if status != "HOLDS" && status != "FALSE-TODAY" {
            problems.push(format!("{id}: status `{status}` is neither HOLDS nor FALSE-TODAY"));
        }
        if status == "FALSE-TODAY" && !(r[4].contains("Story ") || r[4].contains("DW-")) {
            problems.push(format!("{id}: FALSE-TODAY must name the story or ledger entry that fixes it (column five)"));
        }
        let sentence = &r[2];
        if sentence.contains(". ") || sentence.matches('.').count() > 1 && !sentence.ends_with('.') {
            problems.push(format!("{id}: the argument is not ONE sentence (an argument nobody can write in one sentence is itself the finding)"));
        }
        let premises = ticked(&r[3]);
        if premises.is_empty() {
            problems.push(format!("{id}: no premise is named"));
        }
        for p in premises {
            let Some((name, reviewed)) = p.split_once('=') else {
                problems.push(format!("{id}: premise `{p}` is not NAME=value"));
                continue;
            };
            match code.get(name) {
                None => problems.push(format!("{id}: premise `{name}` is not a value the code exposes")),
                Some(now) if now != reviewed => problems.push(format!("{id}: premise `{name}` was reviewed at `{reviewed}` and the code now says `{now}`: re-read the argument, then move its stamp")),
                Some(_) => {},
            }
        }
    }
    assert!(problems.is_empty(), "a premise moved under an argument:\n  {}", problems.join("\n  "));
}

/// R6: the register names the checkpoint retirement threshold (DW-511) and every placeholder, and a placeholder cannot be listed as final.
#[test]
fn the_register_names_the_placeholders_and_the_checkpoint_retirement_threshold() {
    let table = checked_rows(REGISTER, "5. ", 2);
    let mut problems = Vec::new();
    let listed = unique_map(&table, "5", |r| untick(&r[1]), &mut problems);
    // Placeholders the code shows by its value: the sentinel `u64::MAX` and the empty list.
    let mut detected: BTreeSet<&str> = BTreeSet::new();
    for (name, v) in [
        ("AGC_CHECKPOINT_RETIREMENT_H_MAINNET", tari_transaction_components::consensus::consensus_constants::AGC_CHECKPOINT_RETIREMENT_H_MAINNET),
        ("AGC_CHECKPOINT_RETIREMENT_H_TESTNET", tari_transaction_components::consensus::consensus_constants::AGC_CHECKPOINT_RETIREMENT_H_TESTNET),
        ("AGC_CHECKPOINT_RETIREMENT_H_LOCALNET", tari_transaction_components::consensus::consensus_constants::AGC_CHECKPOINT_RETIREMENT_H_LOCALNET),
    ] {
        if v == u64::MAX {
            detected.insert(name);
        }
    }
    for (name, empty) in [
        ("FOUNDER_COMPILED_CHECKPOINTS_MAINNET", tari_transaction_components::consensus::consensus_constants::FOUNDER_COMPILED_CHECKPOINTS_MAINNET.is_empty()),
        ("FOUNDER_COMPILED_CHECKPOINTS_TESTNET", tari_transaction_components::consensus::consensus_constants::FOUNDER_COMPILED_CHECKPOINTS_TESTNET.is_empty()),
        ("FOUNDER_COMPILED_CHECKPOINTS_LOCALNET", tari_transaction_components::consensus::consensus_constants::FOUNDER_COMPILED_CHECKPOINTS_LOCALNET.is_empty()),
    ] {
        if empty {
            detected.insert(name);
        }
    }
    // Placeholders the code cannot show: the rule is stated here ONCE. Whoever supplies the real value edits this list and the register together.
    // `CITY_KEYS_SHA256` and `CITY_KEYS_TESTNET_SHA256`: `Resources/city-signing-keys.bin` (MainNet) and its byte copy `-testnet.bin` (TestNet, Story 6.7a)
    // are a placeholder whose secret keys nobody holds (city_keys.rs).
    // `AGC_ASSUMED_LAUNCH_HASHRATE` / `AGC_MIN_DIFFICULTY_MAINNET`: a stated assumption (D-816), not a measurement.
    let stated: BTreeMap<&str, &str> = BTreeMap::from([
        ("CITY_KEYS_SHA256", "PLACEHOLDER"),
        ("CITY_KEYS_TESTNET_SHA256", "PLACEHOLDER"),
        // `FOUNDATION_GENESIS_SIGNER_SLH_HALF` (Story 23.4): the SLH-DSA half of every network's Foundation signer is the hash of a public label
        // (foundation.rs `placeholder_slh_half`), so no Foundation signature verifies on MainNet or TestNet until Story 23.8.
        ("FOUNDATION_GENESIS_SIGNER_SLH_HALF", "PLACEHOLDER"),
        // `FOUNDER_CHECKPOINT_SLH_HALF` (Story 23.5): the SLH-DSA half of MainNet's and TestNet's founder checkpoint key is the hash of a public label
        // (consensus_constants.rs), so no checkpoint and no re-key verifies there until Story 23.8.
        ("FOUNDER_CHECKPOINT_SLH_HALF", "PLACEHOLDER"),
        ("AGC_ASSUMED_LAUNCH_HASHRATE", "ASSUMPTION"),
        ("AGC_MIN_DIFFICULTY_MAINNET", "ASSUMPTION"),
    ]);
    for name in &detected {
        match listed.get(*name).map(String::as_str) {
            Some("PLACEHOLDER") => {},
            Some(other) => problems.push(format!("`{name}` holds a placeholder value in the code and the register lists it as `{other}`")),
            None => problems.push(format!("`{name}` holds a placeholder value in the code and is not in register section 5")),
        }
    }
    for (name, status) in &stated {
        match listed.get(*name).map(String::as_str) {
            Some(s) if s == *status => {},
            Some(other) => problems.push(format!("`{name}` must be listed as `{status}` (see the comment in this test), the register says `{other}`")),
            None => problems.push(format!("`{name}` is a {status} and is not in register section 5")),
        }
    }
    for (name, status) in &listed {
        if !["PLACEHOLDER", "ASSUMPTION"].contains(&status.as_str()) {
            problems.push(format!("section 5 row `{name}` has the status `{status}`; a row there is a PLACEHOLDER or an ASSUMPTION"));
        }
        if status == "PLACEHOLDER" && !detected.contains(name.as_str()) && !stated.contains_key(name.as_str()) {
            problems.push(format!("`{name}` is listed as a PLACEHOLDER but the code no longer shows one (its value moved, or this test does not know it): move it out of section 5 deliberately"));
        }
    }
    // DW-511 is the checkpoint retirement threshold: the register must name it, with its three values and `R_a`.
    for needle in ["DW-511", "R_a", "AGC_CHECKPOINT_RETIREMENT_H_MAINNET", "launch-security.md"] {
        if !REGISTER.contains(needle) {
            problems.push(format!("the register does not mention `{needle}` (the checkpoint retirement threshold)"));
        }
    }
    assert!(problems.is_empty(), "placeholders and the retirement threshold:\n  {}", problems.join("\n  "));
}

/// AGC-28's pass: no float and no unordered iteration in the consensus directories of `docs/consensus-paths.txt`. A finding that remains is
/// recorded in register section 6 with the ledger entry that holds it; the lint never allow-lists a hit silently.
#[test]
fn the_consensus_directories_hold_no_float_and_no_unordered_iteration() {
    let root = repo_root();
    let paths = path_list();
    assert!(paths.len() >= 5, "docs/consensus-paths.txt lists {} directories", paths.len());
    for p in &paths {
        assert!(root.join(p).is_dir(), "docs/consensus-paths.txt names `{p}`, which is not a directory");
    }
    let mut problems = Vec::new();
    let mut accepted: BTreeMap<String, (usize, String)> = BTreeMap::new();
    for r in checked_rows(REGISTER, "6. ", 2) {
        let e = accepted.entry(untick(&r[0])).or_insert((0, r[1].clone()));
        e.0 += 1; // one row per occurrence: identical lines in a file each need their own row
    }
    problems.extend(judge_hits(&lint_tree(), &accepted));
    assert!(problems.is_empty(), "the lint found:\n  {}", problems.join("\n  "));
}

/// R5: a planted `f64` and a planted `HashMap` iteration each fail the lint, in a source the lint would otherwise pass.
#[test]
fn the_lint_fails_on_a_planted_float_and_a_planted_hashmap_iteration() {
    let clean = "use std::collections::BTreeMap;\nfn f(m: &BTreeMap<u32, u32>) -> u32 { m.values().sum() }\n";
    assert!(lint_source("clean.rs", clean).is_empty());

    let float = "fn f(x: u64) -> u64 { (x as f64 * 0.995) as u64 }\n";
    let h = lint_source("planted_float.rs", float);
    assert!(h.iter().all(|h| h.kind == "float") && h.len() == 1, "{h:?}");

    let map = "use std::collections::HashMap;\nfn f() -> u64 {\n    let mut m = HashMap::new();\n    m.insert(1u32, 2u64);\n    let mut s = 0;\n    for (_, v) in &m { s = s * 31 + v; }\n    s\n}\n";
    let h = lint_source("planted_map.rs", map);
    assert!(h.len() == 1 && h[0].kind == "unordered-iteration" && h[0].line == 6, "{h:?}");

    let field = "struct S { by_city: HashMap<u32, u64> }\nimpl S { fn g(&self) -> Vec<u64> { self.by_city.values().copied().collect() } }\n";
    let h = lint_source("planted_field.rs", field);
    assert!(h.len() == 1 && h[0].kind == "unordered-iteration", "{h:?}");

    // not findings: a lookup, a comment, a string, a tuple index, a test module
    let fine = "use std::collections::HashMap;\n// a f64 in a comment\nfn f(m: &HashMap<u32, u32>, t: (u8, (u8, u8))) -> Option<u32> {\n    let _s = \"f64 0.5\";\n    let _x = t.1.0;\n    m.get(&1).copied()\n}\n#[cfg(test)]\nmod tests { fn g(x: f64) -> f64 { x } }\n";
    assert!(lint_source("fine.rs", fine).is_empty(), "{:?}", lint_source("fine.rs", fine));

    // a multi-line string holding `f64` and `0.5` is not a finding
    let ml = "fn f() -> &'static str {\n    \"first line f64\n     second line 0.5 f64\\\n     third f64\"\n}\n";
    assert!(lint_source("multiline.rs", ml).is_empty(), "{:?}", lint_source("multiline.rs", ml));

    // a name rebound from a hash type to an ordered one is not a finding, and is again once rebound to a hash type
    let rebound = "use std::collections::{BTreeSet, HashSet};\nfn f() -> u64 {\n    let out = HashSet::<u64>::new();\n    let _ = out.len();\n    let out = BTreeSet::<u64>::new();\n    out.into_iter().sum()\n}\n";
    assert!(lint_source("rebound.rs", rebound).is_empty(), "{:?}", lint_source("rebound.rs", rebound));
    let rebound_ordered = "use std::collections::{BTreeMap, HashMap};\nfn f() -> u64 {\n    let m = HashMap::<u32, u64>::new();\n    let _ = m.len();\n    let m = BTreeMap::<u32, u64>::new();\n    m.values().sum()\n}\n";
    assert!(lint_source("rebound_map.rs", rebound_ordered).is_empty());

    // a hash-typed PARAMETER iterated is a finding
    let param_keys = "use std::collections::HashMap;\nfn f(m: &HashMap<u32, u64>) -> Vec<u32> {\n    m.keys().copied().collect()\n}\n";
    let h = lint_source("param_keys.rs", param_keys);
    assert!(h.len() == 1 && h[0].kind == "unordered-iteration" && h[0].line == 3, "{h:?}");
    let param_into = "use std::collections::HashSet;\nfn f(s: HashSet<u32>) -> u32 {\n    s.into_iter().sum()\n}\n";
    let h = lint_source("param_into.rs", param_into);
    assert!(h.len() == 1 && h[0].kind == "unordered-iteration" && h[0].line == 3, "{h:?}");

    // a NEW copy of an accepted line is a finding: one accepted row allows one occurrence
    let twice = "use std::collections::HashMap;\nfn f(m: &HashMap<u32, u64>) -> u64 {\n    let a: u64 = m.values().sum();\n    let a2: u64 = m.values().sum();\n    a + a2\n}\nfn g(m: &HashMap<u32, u64>) -> u64 {\n    let a: u64 = m.values().sum();\n    a\n}\n";
    let hits = lint_source("twice.rs", twice);
    let same: Vec<&Hit> = hits.iter().filter(|h| h.text == "let a: u64 = m.values().sum();").collect();
    assert_eq!(same.len(), 2, "{hits:?}");
    let mut accepted = BTreeMap::new();
    accepted.insert(hit_key(same[0]), (1usize, "outside consensus: planted".to_string()));
    accepted.insert(hit_key(&hits[1]), (1usize, "outside consensus: planted".to_string()));
    let problems = judge_hits(&hits, &accepted);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("occurrence 2"), "{problems:?}");
    accepted.insert(hit_key(same[0]), (2usize, "outside consensus: planted".to_string()));
    assert!(judge_hits(&hits, &accepted).is_empty());

    // production code AFTER a test module is still judged (the R5 scratch proof planted its f64 at the end of a file that has tests above)
    let after = "fn a() {}\n#[cfg(test)]\nmod tests {\n    fn t(x: f64) -> f64 { x }\n}\nfn b(x: f64) -> f64 { x }\n";
    let h = lint_source("after_tests.rs", after);
    assert!(h.len() == 1 && h[0].line == 6, "{h:?}");
}

/// The register's own parser and the path list are well formed.
#[test]
fn the_register_and_the_path_list_are_well_formed() {
    assert!(REGISTER.contains("D-828"));
    let paths = path_list();
    let unique: BTreeSet<_> = paths.iter().collect();
    assert_eq!(unique.len(), paths.len(), "docs/consensus-paths.txt lists a directory twice");
    for p in &paths {
        assert!(!p.starts_with('/') && !p.contains(".."), "`{p}` must be a repo-relative directory");
    }
    assert!(PATHS.contains("Story 17.5"), "the path list says that Story 17.5 reads it");
}

/// A maintainer's aid, not a check: `cargo test --release consensus_register::dump -- --ignored --nocapture` prints every name the register
/// must hold with the value the code has now (the second column of a section 2 row).
#[test]
#[ignore = "prints the code's values for whoever edits docs/consensus-register.md"]
fn dump_the_code_values() {
    for (k, v) in code_values() {
        println!("VALUE {k} = {v}");
    }
}
