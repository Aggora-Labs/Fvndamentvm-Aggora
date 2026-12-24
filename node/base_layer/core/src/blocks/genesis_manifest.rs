// Story 7.4a (D-214 section 4, D-215 item 5): the DRAFT genesis manifest, the code half.
//
// **What this is.** Every genesis-frozen input of an AGC network, rendered as one canonical text (UTF-8, LF, one
// `name = value` per line, sorted by name, no timestamp, no path of this machine), and the `sha256` of that text. The AGC
// genesis block carries that digest in the bytes it already hashes (32 raw bytes appended to its not-before text, which
// `AgcBlockHeader::hash_for_network` chains through `pow`), so **`G`, the chain's identity, differs whenever any frozen
// parameter differs**. No header field, no codec change, no byte on the wire other than the genesis not-before text.
//
// **What it is not.** It records no final hash and stamps nothing: Story 7.4 (the founder-owned remainder, 7.4b) does that. The
// manifest says `DRAFT [CANDIDATE]` on its face until then. Nothing here is audited (I-9).
//
// **The inputs only.** `G` and the aux-chain id are DERIVED from the genesis, so they live in `genesis/MANIFEST.derived` and
// never inside the digest (a manifest that listed `G` inside its own digest would be circular).
//
// **Every `consensus` row of the register is an input (Story 17.24, D-828, DW-897).** Each row of class `consensus` of `docs/consensus-register.md` section 2
// is carried by a line here: a `constant.<row>` line ([`constant_inputs`]) or a line that already carried it. The table that says which is
// `CARRIERS` in `agc_node`'s `consensus_register.rs`, whose test fails by name for a row with none. None of them gained a `mechanisms.md`
// section 2 row. The values are those in force at HEIGHT 0: a later constants entry is an activation of the running chain, and a manifest that
// read it would give that chain another `G`. So two builds that differ only in a LATER entry share `G`. A constant with
// no `consensus` row is carried by [`rule_inputs`] (below); behaviour that is no constant has no line yet (`owed_carrier.txt`).
//
// **The rules with no register row (Story 26.2)** are lines of [`rule_inputs`], and the merge-mining aux-chain id is `merge_mining.aux_chain_id`.
// **An activation is not in `G`.** Only the constants entry at height 0 is read. MainNet's later entries differ from it in
// `effective_from_height` and in the coinbase maturity of the legacy Tari outputs, which no AGC rule reads (tested in
// `agc_node`'s `consensus_register`); a later entry that changed any other field would need its own line.
//
// **Extending it.** One line per input: add the line in `Inputs::for_network`, re-render the committed files
// (`genesis/render.sh`, which says how), and re-pin the genesis hashes. A new `mechanisms.md` section 2 row fails
// `section2_table_is_compared_row_by_row` until it is added to [`section2`] (or to [`SECTION2_NOT_COMPARED`] with its reason).
//
// This file names no AGC block type on purpose: the reachability scan (`agc_block_types_are_reachable_from_no_live_path`)
// covers it. The genesis builder calls [`inputs_digest`] and [`carry`]; the tests that build blocks are in
// `agc_block/genesis_manifest_tests.rs`.

use std::{collections::BTreeMap, sync::OnceLock};

use sha2::{Digest, Sha256};
use tari_common::configuration::Network;
use tari_transaction_components::{
    consensus::{
        consensus_constants::{
            AGC_ASSUMED_LAUNCH_HASHRATE,
            AGC_DIFFICULTY_BLOCK_WINDOW,
            AGC_DIFFICULTY_RISE_CAP_PERMILLE,
            AGC_MAIN_CURVE_TOTAL,
            MAX_MONERO_COINBASE_PREFIX_SIZE,
            POW_BACKOFF_DISABLED,
        },
        ConsensusConstants,
    },
    tari_proof_of_work::PowAlgorithm,
};

use crate::{
    chain_storage::{
        agc_state::{MAX_BRANCH_BYTES, MAX_BRANCH_LEN},
        city_counters::{ROSTER_LEN, ROSTER_SHA256},
        city_keys,
        roots::ROOT_WINDOW_LEN,
        foundation::{
            genesis_signer_key,
            rekey::REKEY_FOUNDER_SIGNATURES,
            FOUNDATION_PURPOSE_MAX_BYTES,
            GENESIS_THRESHOLD,
            PERMUTATION_SHA256,
            MAX_FOUNDATION_SIGNATURES,
            MAX_SIGNERS,
        },
    },
    consensus::checkpoints::{
        CHECKPOINT_DOMAIN,
        CHECKPOINT_SIGNATURE_WIRE_BYTES,
        CHECKPOINT_WIRE_HEADER_BYTES,
        MAX_CHECKPOINT_SIGNATURES,
        MAX_CHECKPOINT_WIRE_BYTES,
        MAX_PENDING_CHECKPOINTS,
        WORK_PARITY_PERCENT,
    },
    validation::payment::{
        BN254_FR_MODULUS_BE,
        CT_LEN,
        GENESIS_VK_SHA256,
        GENESIS_VK_TWO_INPUT_SHA256,
        LABEL_TWO_INPUT_TRANSACTION,
        PAIR_FIRST_WIRE_LEN,
        PAIR_STATEMENT_LEN,
        PAIR_TAG_LEN,
        PAIR_TRAILER_LEN,
        PAIR_TWO_INPUT_FIRST_WIRE_LEN,
        PAIR_TWO_INPUT_STATEMENT_LEN,
        PAIR_TWO_INPUT_WIRE_LEN,
        PAIR_WIRE_LEN,
        PROOF_LEN,
        ROSTER_SIZE,
        TAG_FIELD_LEN,
    },
};

/// `reference/phase1-math/k_table.bin.sha256` (D-6): the sha256 of the frozen k table. A genesis ARTIFACT (`artifact.k_table.sha256`): the chain's circuits prove the
/// demurrage against the k tree built from it, and the supply digest and the wallet read it. ⛔ It is NOT on the payment path: the node's payment validation
/// reads no `k` and loads no table (Story 24.7a), so this literal is all the node keeps of it here.
pub(crate) const K_TABLE_SHA256: &str = "dd653c0e9a1dfe213070ed16276689193de7ef042650f9520188f61779249561";

/// Story 1.26 (D-843, `docs/mechanisms.md` §2 `ALLOCATION_INPUTS`): the sha256 of `Resources/allocation-inputs-worldbank.csv`, the World
/// Bank snapshot (population, land, GDP) the roster's amounts follow. A genesis input; the file is not read by the node (the chain reads
/// amounts, never the rule), and a test recomputes this literal from the file on disk and from its `.sha256`.
pub const ALLOCATION_INPUTS_SHA256: &str = "f2cc0b0db1fb6ea89bceabefab1acc97c7d2d897566c7ec8d3df00e6517e6a19";
/// The width of the digest the genesis carries: the full sha256, never truncated.
pub const DIGEST_LEN: usize = 32;

/// The manifest's format line: a change of the rendering rules is a new format, hence a new digest.
pub const FORMAT: &str = "AGC-GENESIS-INPUTS/1";

/// The manifest's status line. ⛔ Story 7.4b changes it, on purpose, when it stamps the genesis; until then the manifest is a draft and
/// nothing here is a published genesis.
pub const STATUS: &str = "DRAFT [CANDIDATE] (Story 7.4a; not a published genesis; nothing clears I-9)";

/// The lower-case name of a network, as the committed files are named (`genesis/MANIFEST.<name>.inputs`).
pub fn network_name(network: Network) -> &'static str {
    match network {
        Network::MainNet => "mainnet",
        Network::TestNet => "testnet",
        Network::LocalNet => "localnet",
    }
}

/// The three AGC networks, in the order the committed files list them.
pub const NETWORKS: [Network; 3] = [Network::MainNet, Network::TestNet, Network::LocalNet];

/// One network's genesis-frozen inputs: a map from a line's name to its value. Sorted by name by construction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inputs(BTreeMap<String, String>);

fn hex32(bytes: &[u8]) -> String {
    hex::encode(bytes)
}

fn join(values: &[u128]) -> String {
    values.iter().map(u128::to_string).collect::<Vec<_>>().join(",")
}

/// The whole `proof_of_work` map as one line: one `Name{...}` per algorithm, sorted by that text (the map itself has no order), joined by `;`.
fn proof_of_work_line(constants: &ConsensusConstants) -> String {
    let mut rows: Vec<String> = constants
        .current_permitted_pow_algos()
        .into_iter()
        .map(|algo| {
            format!(
                "{algo:?}{{max_difficulty={},min_difficulty={},target_time={}}}",
                constants.max_pow_difficulty(algo).as_u64(),
                constants.min_pow_difficulty(algo).as_u64(),
                constants.pow_target_block_interval(algo)
            )
        })
        .collect();
    rows.sort_unstable();
    rows.join(";")
}

/// The compiled-in checkpoint list as one line: `height:hash` pairs sorted by height then hash, joined by `,`; `none` when empty.
fn compiled_checkpoints_line(checkpoints: &[(u64, [u8; 32])]) -> String {
    if checkpoints.is_empty() {
        return "none".to_string();
    }
    let mut sorted = checkpoints.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    sorted.iter().map(|(height, hash)| format!("{height}:{}", hex32(hash))).collect::<Vec<_>>().join(",")
}

/// **Story 17.24 (D-828, DW-897): the `constant.*` inputs of `network`**: the consensus constants of the register that no other line carried.
/// A line is `constant.<the register row's name>`; its value is read from the compiled constant, for a per-network one the value of THIS
/// network (`constant.FOUNDER_COMPILED_CHECKPOINTS` has no network in its name). The `ConsensusConstants` fields are the entry in force at
/// height 0. The names are listed without the `constant.` prefix.
///
/// Every rendered text here is part of `G`, the Rust names included (`blockchain_version` and the algorithm in `proof_of_work` through
/// `Debug`, `pow_variant` through `PowVariant::name`): renaming one moves the genesis although no rule changed.
fn constant_inputs(network: Network, c: &ConsensusConstants) -> Vec<(&'static str, String)> {
    let versions = c.valid_blockchain_version_range();
    let algo = PowAlgorithm::RandomXM;
    vec![
        // Module-level constants.
        ("AGC_ASSUMED_LAUNCH_HASHRATE", AGC_ASSUMED_LAUNCH_HASHRATE.to_string()),
        ("AGC_DIFFICULTY_BLOCK_WINDOW", AGC_DIFFICULTY_BLOCK_WINDOW.to_string()),
        ("AGC_DIFFICULTY_RISE_CAP_PERMILLE", AGC_DIFFICULTY_RISE_CAP_PERMILLE.to_string()),
        ("AGC_MAIN_CURVE_TOTAL", AGC_MAIN_CURVE_TOTAL.to_string()),
        ("BN254_FR_MODULUS_BE", hex32(&BN254_FR_MODULUS_BE)),
        ("CHECKPOINT_DOMAIN", std::str::from_utf8(CHECKPOINT_DOMAIN).expect("an ASCII domain tag").to_string()),
        ("CHECKPOINT_SIGNATURE_WIRE_BYTES", CHECKPOINT_SIGNATURE_WIRE_BYTES.to_string()),
        ("CHECKPOINT_WIRE_HEADER_BYTES", CHECKPOINT_WIRE_HEADER_BYTES.to_string()),
        // Story 23.3 (D-844, DW-1573): the hybrid authority signature's parameter set, context string and widths (`mechanisms.md` §1.5). The city key table's
        // sha256 (the artifact line below) pins the keys; these pin what a key and a signature ARE.
        ("CITY_KEY_BYTES", city_keys::CITY_KEY_BYTES.to_string()),
        ("CITY_SIGNATURE_BYTES", city_keys::CITY_SIGNATURE_BYTES.to_string()),
        ("FOUNDER_COMPILED_CHECKPOINTS", compiled_checkpoints_line(ConsensusConstants::founder_compiled_checkpoints(network))),
        ("HYBRID_CONTEXT", std::str::from_utf8(phase1_math::HYBRID_CONTEXT).expect("an ASCII context string").to_string()),
        ("HYBRID_SLH_DSA_PARAMETER_SET", city_keys::HYBRID_PARAMETER_SET.to_string()),
        // Story 23.7: `k1`'s own widths, the one Ed25519-only key left (the first sync); every other key above and in section 2 is hybrid.
        ("K1_KEY_BYTES", city_keys::K1_KEY_BYTES.to_string()),
        ("K1_SIGNATURE_BYTES", city_keys::K1_SIGNATURE_BYTES.to_string()),
        ("LABEL_TWO_INPUT_TRANSACTION", LABEL_TWO_INPUT_TRANSACTION.to_string()),
        ("MAX_BRANCH_BYTES", MAX_BRANCH_BYTES.to_string()),
        ("MAX_BRANCH_LEN", MAX_BRANCH_LEN.to_string()),
        ("MAX_CHECKPOINT_SIGNATURES", MAX_CHECKPOINT_SIGNATURES.to_string()),
        ("MAX_CHECKPOINT_WIRE_BYTES", MAX_CHECKPOINT_WIRE_BYTES.to_string()),
        ("MAX_MONERO_COINBASE_PREFIX_SIZE", MAX_MONERO_COINBASE_PREFIX_SIZE.to_string()),
        ("MAX_PENDING_CHECKPOINTS", MAX_PENDING_CHECKPOINTS.to_string()),
        ("PAIR_FIRST_WIRE_LEN", PAIR_FIRST_WIRE_LEN.to_string()),
        ("PAIR_STATEMENT_LEN", PAIR_STATEMENT_LEN.to_string()),
        ("PAIR_TAG_LEN", PAIR_TAG_LEN.to_string()),
        ("PAIR_TRAILER_LEN", PAIR_TRAILER_LEN.to_string()),
        ("PAIR_TWO_INPUT_FIRST_WIRE_LEN", PAIR_TWO_INPUT_FIRST_WIRE_LEN.to_string()),
        ("PAIR_TWO_INPUT_STATEMENT_LEN", PAIR_TWO_INPUT_STATEMENT_LEN.to_string()),
        ("PAIR_TWO_INPUT_WIRE_LEN", PAIR_TWO_INPUT_WIRE_LEN.to_string()),
        ("PAIR_WIRE_LEN", PAIR_WIRE_LEN.to_string()),
        ("POW_BACKOFF_DISABLED", POW_BACKOFF_DISABLED.to_string()),
        // Story 23.7: the D-846 limit that is not a section 2 row (`mechanisms.md` §5 item 11): a re-key's founder half carries exactly this many signatures.
        ("REKEY_FOUNDER_SIGNATURES", REKEY_FOUNDER_SIGNATURES.to_string()),
        ("ROOT_WINDOW_LEN", ROOT_WINDOW_LEN.to_string()),
        ("WORK_PARITY_PERCENT", WORK_PARITY_PERCENT.to_string()),
        // The inherited `ConsensusConstants` fields, at height 0.
        ("aux_chain_merkle_proof_depth_binding", c.aux_chain_merkle_proof_depth_binding().to_string()),
        ("blockchain_version", format!("{:?}", c.blockchain_version())),
        ("derive_monero_coinbase_hasher", c.derive_monero_coinbase_hasher().to_string()),
        ("difficulty_block_window", c.difficulty_block_window().to_string()),
        ("effective_from_height", c.effective_from_height().to_string()),
        ("future_time_limit", c.future_time_limit_seconds().to_string()),
        ("max_difficulty", c.max_pow_difficulty(algo).as_u64().to_string()),
        ("max_extra_field_size", c.max_extra_field_size().to_string()),
        ("max_randomx_seed_height", c.max_randomx_seed_height().to_string()),
        ("median_timestamp_count", c.median_timestamp_count().to_string()),
        ("min_difficulty", c.min_pow_difficulty(algo).as_u64().to_string()),
        ("pow_backoff_cap", c.pow_backoff_cap().to_string()),
        ("pow_variant", c.pow_variant().name().to_string()),
        ("pre_mine_value", c.pre_mine_value().as_u64().to_string()),
        ("proof_of_work", proof_of_work_line(c)),
        // Story 19.2c (D-905 question 4): the Monero major version that names RandomX v2, a field of the entry (it left the module constant
        // `PowVariant::RANDOMX_V2_FIRST_MAJOR_VERSION`); `none` at height 0 on every network. Read from the entry at height 0 only, so a later
        // entry that names a number does not move G.
        ("randomx_v2_first_major_version", c.randomx_v2_first_major_version().map_or_else(|| "none".to_string(), |n| n.to_string())),
        ("strict_merkle_tree_parameter_decoding", c.strict_merkle_tree_parameter_decoding().to_string()),
        ("target_time", c.pow_target_block_interval(algo).to_string()),
        ("valid_blockchain_version_range", format!("{}..={}", versions.start(), versions.end())),
    ]
}

/// **Story 26.2 (D-919, D-925): the rules the chain had in code and in no manifest line.** Each file hands over its own values
/// (its `genesis_values` function), so no value is typed a second time. A name is used once across these and [`constant_inputs`]
/// (`put` panics otherwise). `agc_node`'s `consensus_register` test holds the list of names against this one.
pub fn rule_inputs() -> Vec<(&'static str, String)> {
    use crate::{
        chain_storage::{agc_state::retirement, awards, city_counters, foundation, poseidon2},
        proof_of_work::{lwma_diff, monero_rx, pow_backoff},
    };
    [
        crate::blocks::agc_block::all_genesis_values(),
        retirement::genesis_values(),
        awards::genesis_values(),
        city_counters::genesis_values(),
        foundation::genesis_values(),
        foundation::rekey::genesis_values(),
        foundation::term::genesis_values(),
        poseidon2::genesis_values(),
        lwma_diff::genesis_values(),
        monero_rx::genesis_values(),
        pow_backoff::genesis_values(),
        crate::validation::payment::wire_genesis_values(),
        tari_transaction_components::tari_proof_of_work::genesis_values(),
        agc_plonk_verifier::genesis_values(),
        agc_poseidon2::genesis_values(),
        phase1_math::genesis_values(),
    ]
    .concat()
}

impl Inputs {
    /// Every input of `network`, from the compiled-in constants. A pure function of the network: no clock, no file, no path.
    ///
    /// The artifact files enter through their sha256, the literal each owning module already holds and checks against the
    /// embedded bytes at start-up (`k_table`, the verification key, the roster, the permutation and the city key table). A test
    /// (`every_artifact_literal_is_the_sha256_of_its_committed_file`) recomputes each from the file on disk and from its `.sha256`,
    /// so a literal cannot drift from its file, and the digest therefore moves with the bytes.
    pub fn for_network(network: Network) -> Self {
        Self::for_network_with(network, &ConsensusConstants::for_network_at_height(network, 0))
    }

    /// [`for_network`](Self::for_network) with the `ConsensusConstants` entry in force at height 0 given (Story 19.13b: the one seam, so a test can render the inputs of a constants
    /// vector without a process environment; `for_network` passes the network's own).
    pub fn for_network_with(network: Network, c: &ConsensusConstants) -> Self {
        let mut m: BTreeMap<String, String> = BTreeMap::new();
        let mut put = |name: &str, value: String| {
            assert!(!value.contains('\n'), "a manifest value is one line: {name}");
            let old = m.insert(name.to_string(), value);
            assert!(old.is_none(), "a manifest name is used once: {name}");
        };
        put("manifest.format", FORMAT.to_string());
        put("manifest.network", network_name(network).to_string());
        // Story 17.23 (D-829 A7): the launch nonce. A relaunch MUST change it (`genesis/LAUNCHES`, test `launch_nonce_*`).
        put("launch.nonce", ConsensusConstants::agc_launch_nonce(network).to_string());
        put("manifest.status", STATUS.to_string());

        // The artifacts, each by its sha256 and its documented rebuild command (genesis/build.sh runs them).
        put("artifact.city_keys.sha256", city_keys::expected_sha256(network).to_string());
        put(
            "artifact.city_keys.status",
            match network {
                // Story 5.1a: a PLACEHOLDER whose secret keys nobody holds. 7.4b must see this line.
                Network::MainNet | Network::TestNet => "PLACEHOLDER (secret keys held by nobody; replaced before a real genesis)",
                Network::LocalNet => "PUBLISHED-WORTHLESS (secrets published on purpose, LocalNet only; D-129)",
            }
            .to_string(),
        );
        put("artifact.city_permutation.sha256", PERMUTATION_SHA256.to_string());
        put("artifact.k_table.sha256", K_TABLE_SHA256.to_string());
        put("artifact.roster.sha256", ROSTER_SHA256.to_string());
        // Story 1.26 (D-843): the World Bank snapshot the roster's amounts follow, a genesis input beside the roster it explains.
        put("artifact.allocation_inputs.sha256", ALLOCATION_INPUTS_SHA256.to_string());
        put("artifact.verification_key.sha256", GENESIS_VK_SHA256.to_string());
        // Story 14.8a (D-234 section 3, D-222 item 1): the SECOND compiled-in key, the two-input payment circuit's, a genesis input like the first.
        put("artifact.verification_key_two_input.sha256", GENESIS_VK_TWO_INPUT_SHA256.to_string());

        // Roster sizes: ROSTER_SIZE is membership (the live roster), CITY_ID_BOUND (in `mechanisms.*`) is circuit headroom.
        put("roster.len", ROSTER_LEN.to_string());
        put("roster.live_size", ROSTER_SIZE.to_string());

        // The keys of this network (D-210, D-212). LocalNet's Foundation signer is the hash-to-point placeholder; the feature-gated
        // published LocalNet signer is a build-time test device and is not an input (D-206). Story 23.4 (D-844): the key is the 64-byte hybrid key;
        // its SLH-DSA half is a placeholder nobody can sign with on every network until Story 23.8, so no Foundation signature verifies yet.
        let signer_status = match network {
            Network::MainNet => "Ed25519 half REAL (Prem, director for the lean MVP; D-210); SLH-DSA half PLACEHOLDER until Story 23.8 (nobody can sign)",
            Network::TestNet => "Ed25519 half TESTNET-OWN (not Prem's real key; D-212); SLH-DSA half PLACEHOLDER until Story 23.8 (nobody can sign)",
            Network::LocalNet => "PLACEHOLDER (hash-to-point Ed25519 half and hashed-label SLH-DSA half; no private half exists)",
        };
        put("foundation.signer_key", hex32(&genesis_signer_key(network)));
        put("foundation.signer_status", signer_status.to_string());
        put("foundation.signer_threshold", GENESIS_THRESHOLD.to_string());
        let checkpoint_keys = ConsensusConstants::founder_checkpoint_keys(network);
        put(
            "founder_checkpoint.keys",
            if checkpoint_keys.is_empty() {
                "none".to_string()
            } else {
                checkpoint_keys.iter().map(|k| hex32(k)).collect::<Vec<_>>().join(",")
            },
        );
        put("founder_checkpoint.retirement_h", ConsensusConstants::agc_checkpoint_retirement_h(network).to_string());
        put("founder_checkpoint.threshold", ConsensusConstants::founder_checkpoint_threshold(network).to_string());

        // Per-network constants (functions of the network and of nothing else).
        put("network.agc_blocks_per_epoch", ConsensusConstants::agc_blocks_per_epoch(network).to_string());
        put("network.agc_coinbase_maturity", ConsensusConstants::agc_coinbase_maturity(network).to_string());
        put("network.agc_first_release_depth", ConsensusConstants::agc_first_release_depth(network).to_string());
        // Story 26.2 (D-919, D-925): the merge-mining aux-chain id of this network, from the function the node calls.
        put("merge_mining.aux_chain_id", hex::encode(crate::blocks::genesis_block::aux_chain_id_of_network(network).as_slice()));
        // Story 26.2: every rule that has no register row of its own, each read from the constant in the file that uses it.
        for (name, value) in rule_inputs() {
            put(&format!("constant.{name}"), value);
        }
        // Story 17.24 (D-828, DW-897): every other consensus constant of the register.
        for (name, value) in constant_inputs(network, c) {
            put(&format!("constant.{name}"), value);
        }

        // The payment's format and note-encryption parameters (D-234 section 2, `docs/note-encryption.md`, "The D-234 format"; Story 14.8 moved them from D-17's 88 B
        // ciphertext and 32 B tag field). The lengths are read from the constants; the named parameters are text. A genesis built with other lengths is another genesis.
        put("note_encryption.cipher", "XOR with a BLAKE2b-512 keystream, NO authentication tag (the commitment check is the authentication)".to_string());
        put("note_encryption.ct_len", CT_LEN.to_string());
        put("note_encryption.curve", "Grumpkin".to_string());
        put("note_encryption.doc", "docs/note-encryption.md, 'The pair-key format (D-848)'".to_string());
        put("note_encryption.handshake_trailer_len", PAIR_TRAILER_LEN.to_string());
        put("note_encryption.kdf", "per-payment key and tag from the pair key and a counter (BLAKE2b-256); the change's key and tag from a change secret and the commitment".to_string());
        put("note_encryption.tag_field_len", TAG_FIELD_LEN.to_string());
        put("note_encryption.tag_len", PAIR_TAG_LEN.to_string());
        put("note_encryption.view_tag", "each output's 4-byte tag; bytes 0..4 of the stored 32-byte tag field".to_string());
        put("payment.proof_len", PROOF_LEN.to_string());
        put("payment.proof_system", "PLONK on gnark v0.16.4, BN254, Aztec Ignition setup (D-233)".to_string());
        put("payment.first_wire_len", PAIR_FIRST_WIRE_LEN.to_string());
        put("payment.two_input_first_wire_len", PAIR_TWO_INPUT_FIRST_WIRE_LEN.to_string());
        put("payment.two_input_wire_len", PAIR_TWO_INPUT_WIRE_LEN.to_string());
        put("payment.wire_len", PAIR_WIRE_LEN.to_string());

        // Emission (`docs/economy.md` sections 2, 3, 4, 9; the economy test parses them).
        // Monero's rule: shift = factor - (target minutes - 1). Story 1.25: at 60 s the factor (D-11's 22, per minute) equals the shift.
        put("emission.factor", (u128::from(phase1_math::EMISSION_SHIFT) + u128::from(tari_transaction_components::consensus::consensus_constants::AGC_TARGET_BLOCK_TIME / 60) - 1).to_string());
        put("emission.money_supply_base_units", phase1_math::MONEY_SUPPLY.to_string());
        put("emission.shift", phase1_math::EMISSION_SHIFT.to_string());
        put("emission.tail_reward_base_units", phase1_math::TAIL_REWARD.to_string());
        put("emission.target_block_time_seconds", tari_transaction_components::consensus::consensus_constants::AGC_TARGET_BLOCK_TIME.to_string());

        // `mechanisms.md` section 2: every row that has a compiled constant (the rest are named in SECTION2_NOT_COMPARED).
        for (symbol, values) in section2() {
            put(&format!("mechanisms.{}", symbol.replace(' ', "")), join(&values));
        }
        Inputs(m)
    }

    /// The canonical text: `name = value\n` per line, sorted by name (byte order), nothing else.
    pub fn render(&self) -> String {
        let mut out = String::new();
        for (name, value) in &self.0 {
            out.push_str(name);
            out.push_str(" = ");
            out.push_str(value);
            out.push('\n');
        }
        out
    }

    /// `sha256` of [`render`](Self::render): the 32 bytes the genesis carries.
    pub fn digest(&self) -> [u8; DIGEST_LEN] {
        Sha256::digest(self.render().as_bytes()).into()
    }

    /// The line names, sorted.
    pub fn names(&self) -> Vec<String> {
        self.0.keys().cloned().collect()
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }

    /// Replaces one line's value. For tests that flip one input and require the genesis hash to move.
    #[cfg(test)]
    pub fn set(&mut self, name: &str, value: &str) {
        assert!(self.0.contains_key(name), "no such input: {name}");
        self.0.insert(name.to_string(), value.to_string());
    }
}

/// The canonical inputs text of `network` (what `genesis/MANIFEST.<network>.inputs` holds, byte for byte).
pub fn inputs_text(network: Network) -> String {
    Inputs::for_network(network).render()
}

/// The digest the AGC genesis of `network` carries. Computed once per process and network.
pub fn inputs_digest(network: Network) -> [u8; DIGEST_LEN] {
    static CACHE: [OnceLock<[u8; DIGEST_LEN]>; 3] = [OnceLock::new(), OnceLock::new(), OnceLock::new()];
    let slot = match network {
        Network::MainNet => 0,
        Network::TestNet => 1,
        Network::LocalNet => 2,
    };
    *CACHE[slot].get_or_init(|| Inputs::for_network(network).digest())
}

/// The not-before text with the digest appended: the bytes the genesis header's `pow_data` holds. The carrier D-215 item 5 asks for:
/// `pow_data` is chained into the block hash, so no codec or header field changes.
pub fn carry(not_before_text: &[u8], digest: &[u8; DIGEST_LEN]) -> Vec<u8> {
    let mut out = Vec::with_capacity(not_before_text.len() + DIGEST_LEN);
    out.extend_from_slice(not_before_text);
    out.extend_from_slice(digest);
    out
}

/// The digest a genesis `pow_data` carries: its last 32 bytes (`None` when shorter than a digest).
pub fn carried_digest(pow_data: &[u8]) -> Option<[u8; DIGEST_LEN]> {
    pow_data.len().checked_sub(DIGEST_LEN).and_then(|from| <[u8; DIGEST_LEN]>::try_from(&pow_data[from..]).ok())
}

/// One network's derived values, for `genesis/MANIFEST.derived`.
pub struct Derived {
    pub network: Network,
    /// `G`: the AGC genesis hash.
    pub genesis_id: [u8; 32],
    /// The merge-mining aux-chain id (the LEGACY genesis's hash, DW-334; see [`DERIVED_NOTE`]).
    pub aux_chain_id: [u8; 32],
    /// The digest the AGC genesis carries.
    pub inputs_digest: [u8; DIGEST_LEN],
    /// Story 16.38 (D-825 §1): `G0`, the genesis hash with `note_root` set to the empty tree's. A derivation input of the first leaf, never a chain prefix.
    pub pre_leaf_genesis_id: [u8; 32],
    /// Story 16.38: the network's first note-tree leaf `L` (index 0), derived from `G0`.
    pub network_leaf: [u8; 32],
    /// Story 16.38: the genesis `note_root`, the depth-40 root of the tree holding `L` alone.
    pub genesis_note_root: [u8; 32],
}

/// What `genesis/MANIFEST.derived` says about the aux-chain id (Story 7.4a's decision, by evidence).
pub const DERIVED_NOTE: &str = "\
# DERIVED, never inside the digest (a manifest listing G inside its own digest would be circular). Generated; never hand-edited.\n\
# G = the AGC genesis hash, which carries the digest of genesis/MANIFEST.<network>.inputs in its not-before bytes (D-215 item 5).\n\
# aux_chain_id = the hash of the LEGACY Tari-format genesis the consensus manager holds (DW-334). It does NOT carry the digest and so does\n\
# not move with the parameters (it is one of the manifest's inputs, merge_mining.aux_chain_id, so G covers it). Decided by evidence (Story 7.4a): it only has to be unique per chain (no AGC network's id equals another's\n\
# or a Tari network's, tested), it is deleted with the legacy genesis (DW-334), and re-pinning it would fork every merge miner's slot.\n\
# genesis_note_root = the genesis block's note_root: the depth-40 root of a tree whose ONE leaf, index 0, is network_leaf (Story 16.38, D-824 section 1,\n\
# DW-1024), so G covers it. network_leaf = H(TAG_NETWORK_LEAF, network byte, pre_leaf_genesis_id as two 128-bit halves). pre_leaf_genesis_id (G0) = the hash\n\
# of the genesis block with note_root set to the EMPTY tree's root: a derivation input with one use, NEVER a chain prefix (G is the identity).\n\
# STATUS: DRAFT [CANDIDATE]. Not a published genesis; Story 7.4b records the final hashes.\n";

/// The text of `genesis/MANIFEST.derived`.
pub fn render_derived(rows: &[Derived]) -> String {
    let mut out = String::from(DERIVED_NOTE);
    for r in rows {
        let n = network_name(r.network);
        out.push_str(&format!("{n}.aux_chain_id = {}\n", hex::encode(r.aux_chain_id)));
        out.push_str(&format!("{n}.genesis_id = {}\n", hex::encode(r.genesis_id)));
        out.push_str(&format!("{n}.genesis_note_root = {}\n", hex::encode(r.genesis_note_root)));
        out.push_str(&format!("{n}.inputs_digest = {}\n", hex::encode(r.inputs_digest)));
        out.push_str(&format!("{n}.network_leaf = {}\n", hex::encode(r.network_leaf)));
        out.push_str(&format!("{n}.pre_leaf_genesis_id = {}\n", hex::encode(r.pre_leaf_genesis_id)));
    }
    out
}

// -------------------------------------------------------------------------------------------------------------------------------
// `mechanisms.md` section 2: the compiled value of every row.

/// Every `mechanisms.md` section 2 row that has a compiled constant, keyed by the row's first cell exactly as the table writes it
/// (backticks removed), valued as the table's bold numbers read in order (in the table's own units). The section 2 test parses the
/// table and compares each row; a row in neither this list nor [`SECTION2_NOT_COMPARED`] fails it.
pub fn section2() -> Vec<(&'static str, Vec<u128>)> {
    use phase1_math as p;
    let coin = p::COIN;
    let per_network = |f: fn(Network) -> u64| NETWORKS.iter().map(|n| u128::from(f(*n))).collect::<Vec<_>>();
    // The cap rule `available × 10 / 100`, asked of the model rather than restated (the rate does not enter it; 0 is any rate).
    let cap_percent = p::Treasury::new(0, 0).cap_for(100, 0);
    vec![
        ("COIN", vec![coin]),
        ("EPOCH_BLOCKS", vec![u128::from(p::BLOCKS_PER_EPOCH)]),
        ("AGC_BLOCKS_PER_EPOCH", per_network(ConsensusConstants::agc_blocks_per_epoch)),
        ("AGC_FIRST_RELEASE_DEPTH", per_network(ConsensusConstants::agc_first_release_depth)),
        ("EPOCHS_PER_YEAR", vec![u128::from(p::foundation::EPOCHS_PER_YEAR)]),
        ("CITY_COUNT", vec![p::CITY_COUNT as u128]),
        ("DEMURRAGE_NUM / DEMURRAGE_DEN", vec![p::STEP_NUM, p::STEP_DEN]),
        (
            "ZONE_DEPOSIT[1..5]",
            (0..5).map(|z| p::zone_amount(z).expect("five zones") / coin).collect(),
        ),
        // Story 1.24 (D-809): the ladder's floors on a region population. Applied once to fill the roster.
        ("ZONE_POPULATION_FLOOR[1..4]", p::ZONE_MIN_POPULATION.iter().map(|&f| u128::from(f)).collect()),
        // Story 1.26 (D-843): Rule B's maximum ceiling (percent) and the four numbers of the allotment. The inputs file's sha256 enters
        // as `artifact.allocation_inputs.sha256`.
        ("COUNTRY_CAP", vec![p::COUNTRY_CAP_NUM * 100 / p::COUNTRY_CAP_DEN]),
        ("ALLOCATION_WEIGHTS", vec![p::ALLOCATION_WEIGHT_LAND.0, p::ALLOCATION_WEIGHT_LAND.1, p::ALLOCATION_WEIGHT_GDP.0, p::ALLOCATION_WEIGHT_GDP.1]),
        ("ALLOCATION_SCORE_MAX", vec![p::ALLOCATION_SCORE_MAX]),
        ("ALLOCATION_ADJUSTMENT", vec![p::ALLOCATION_ADJUSTMENT.0, p::ALLOCATION_ADJUSTMENT.1]),
        ("ALLOCATION_CUT_PROTECTION", vec![p::ALLOCATION_CUT_PROTECTION]),
        ("DECISION_TERM_EPOCHS", vec![u128::from(p::DECISION_TERM_EPOCHS)]),
        ("CITY_ACCRUAL_CEILING", vec![p::CITY_ACCRUAL_CEILING / coin]),
        ("DECISION_NOTICE_EPOCHS", vec![u128::from(p::DECISION_NOTICE_EPOCHS)]),
        ("REMOVAL_WINDOW_EPOCHS", vec![u128::from(p::REMOVAL_WINDOW_EPOCHS)]),
        ("REMOVAL_REASON_MAX_BYTES", vec![p::REMOVAL_REASON_MAX_BYTES as u128]),
        ("CITY_ID_BOUND", vec![u128::from(p::CITY_ID_BOUND)]),
        ("TERM_CHUNKS_PER_BLOCK", vec![p::TERM_CHUNKS_PER_BLOCK as u128]),
        ("TERM_CHUNK_MAX_BYTES", vec![p::TERM_CHUNK_MAX_BYTES as u128]),
        ("TERM_SEAL_MAX_REVISIONS", vec![u128::from(p::TERM_SEAL_MAX_REVISIONS)]),
        ("TERM_MAX_CHUNKS", vec![u128::from(p::TERM_MAX_CHUNKS)]),
        ("TERM_SEAL_MAX_BYTES", vec![p::TERM_SEAL_MAX_BYTES as u128]),
        // Story 16.24 (D-812, D-814): the city re-key's five constants.
        ("REKEY_DELAY_EPOCHS", vec![u128::from(p::REKEY_DELAY_EPOCHS)]),
        ("REKEY_BATCH_MAX_ENTRIES", vec![p::REKEY_BATCH_MAX_ENTRIES as u128]),
        ("REKEY_ITEM_MAX_BYTES", vec![p::REKEY_ITEM_MAX_BYTES as u128]),
        ("REKEY_ITEMS_PER_BLOCK", vec![p::REKEY_ITEMS_PER_BLOCK as u128]),
        ("REKEY_VALID_EPOCHS", vec![u128::from(p::REKEY_VALID_EPOCHS)]),
        ("MAX_CHECKPOINTS", vec![p::MAX_CHECKPOINTS as u128]),
        ("MONTHLY_COMMITMENT_CAP", vec![cap_percent]),
        ("MIN_AWARD_TOTAL", vec![p::MIN_AWARD_TOTAL]),
        ("M3_BLOCK_SHARE", vec![p::M3_BLOCK_SHARE_PERCENT]),
        ("M3_BLOCK_FLOOR_BYTES", vec![p::M3_BLOCK_FLOOR_BYTES]),
        ("MAX_AWARDS_PER_BLOCK", vec![p::MAX_AWARDS_PER_BLOCK as u128]),
        ("MAX_AWARDS_PER_CITY_PER_BLOCK", vec![p::MAX_AWARDS_PER_CITY_PER_BLOCK as u128]),
        ("MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK", vec![p::MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK as u128]),
        ("MAX_AWARD_EXPIRY_EPOCHS", vec![u128::from(p::MAX_AWARD_EXPIRY_EPOCHS)]),
        ("MAX_PRUNE_PER_BLOCK", vec![p::MAX_PRUNE_PER_BLOCK as u128]),
        ("FOUNDATION_MINT", vec![p::foundation::FOUNDATION_MINT / coin]),
        ("FOUNDATION_SPILL_CITIES", vec![p::permutation::FOUNDATION_SPILL_CITIES as u128]),
        // "1 of 1": the threshold, then the number of genesis signers.
        ("FOUNDATION_SIGNER_THRESHOLD", vec![u128::from(GENESIS_THRESHOLD), 1]),
        // Story 23.4 (D-844, D-846): the most signers a set holds, and the most signatures one item carries.
        ("MAX_SIGNERS", vec![MAX_SIGNERS as u128]),
        ("MAX_FOUNDATION_SIGNATURES", vec![MAX_FOUNDATION_SIGNATURES as u128]),
        // Story 23.5 (D-844, D-846): the most signatures a founder checkpoint carries.
        ("MAX_CHECKPOINT_SIGNATURES", vec![MAX_CHECKPOINT_SIGNATURES as u128]),
        ("FOUNDATION_PURPOSE_MAX_BYTES", vec![FOUNDATION_PURPOSE_MAX_BYTES as u128]),
        ("FOUNDATION_MAX_PAYMENTS_PER_BLOCK", vec![p::FOUNDATION_MAX_PAYMENTS_PER_BLOCK as u128]),
        ("MIN_FOUNDATION_PAYMENT", vec![p::MIN_FOUNDATION_PAYMENT]),
        ("FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS", vec![u128::from(p::FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS)]),
        // The table states the bound in whole AGC; the code holds `u64::MAX` base units (the curve's bound only).
        ("MONEY_SUPPLY", vec![p::MONEY_SUPPLY / coin]),
        ("TAIL_EMISSION", vec![p::TAIL_REWARD / coin]),
        // Story 1.25 (D-805, D-810 section 4): the two rows `mechanisms.md` section 2 defines for the first time. Seconds, and blocks.
        ("BLOCK_TARGET", vec![u128::from(tari_transaction_components::consensus::consensus_constants::AGC_TARGET_BLOCK_TIME)]),
        ("MAX_REWIND_DEPTH", vec![u128::from(crate::chain_storage::agc_state::MAX_REWIND_DEPTH)]),
    ]
}

/// Section 2 rows deliberately not compared to a compiled constant, each with the reason. A symbol here must be a row of the table and
/// must not be in [`section2`]. Empty today: every row has a compiled value. A row added to the table with no constant yet goes here
/// (with a reason a reviewer can check) or in [`section2`]; it cannot go in neither.
pub const SECTION2_NOT_COMPARED: &[(&str, &str)] = &[(
    "ALLOCATION_INPUTS",
    "Story 1.26 (D-843): a file and its sha256, not a number; the manifest carries it as `artifact.allocation_inputs.sha256`, which `every_artifact_literal_is_the_sha256_of_its_committed_file` holds to the file",
)];

#[cfg(test)]
mod tests {
    // Overflow in test code panics, which is the desired failure mode for a test.
    #![allow(clippy::arithmetic_side_effects)]
    use super::*;

    const MECHANISMS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../docs/mechanisms.md"));
    const ECONOMY: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../docs/economy.md"));
    const PARAMS_GO: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../circuits/plonk/payment/params.go"));
    const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");

    fn file(rel: &str) -> Vec<u8> {
        std::fs::read(format!("{ROOT}/{rel}")).unwrap_or_else(|e| panic!("{rel}: {e}"))
    }

    fn sha_of(rel: &str) -> String {
        hex::encode(Sha256::digest(file(rel)))
    }

    /// The hash in a committed `.sha256` file (the first word).
    fn committed_sha(rel: &str) -> String {
        let text = String::from_utf8(file(rel)).expect("utf-8");
        text.split_whitespace().next().expect("a hash").to_string()
    }

    /// The numbers in one bold run: separators (`·`, `/`, `of`, `.`, `%`) split it, spaces inside a number are thousands separators.
    /// `None` when the run is not numeric (a word such as "per network").
    fn bold_numbers(run: &str) -> Option<Vec<u128>> {
        let normalised = run.replace('\u{00a0}', " ").replace("..", "|");
        let mut out = Vec::new();
        for part in normalised.split(|c: char| matches!(c, '·' | '/' | '%' | '|' | ',')).flat_map(|p| p.split(" of ")) {
            if part.trim().is_empty() {
                continue; // after a trailing `%`
            }
            let digits: String = part.chars().filter(|c| c.is_ascii_digit()).collect();
            let rest: String = part.chars().filter(|c| !c.is_ascii_digit() && !c.is_whitespace()).collect();
            if digits.is_empty() || !rest.is_empty() {
                return None;
            }
            out.push(digits.parse().ok()?);
        }
        Some(out)
    }

    /// The section 2 table: `(row key, numbers of its value cell's numeric bold runs, in order)`, for every row.
    fn parse_section2() -> Vec<(String, Vec<u128>)> {
        let start = MECHANISMS.find("\n## 2. ").expect("section 2 heading");
        let rest = &MECHANISMS[start + 1..];
        let end = rest[3..].find("\n## 3. ").expect("section 3 heading") + 3;
        let section = &rest[..end];
        let mut rows = Vec::new();
        for line in section.lines().filter(|l| l.starts_with("| `")) {
            let cells: Vec<&str> = line.split('|').collect();
            let key = cells[1].trim().replace('`', "");
            let value_cell = cells[2];
            let mut numbers = Vec::new();
            for (i, run) in value_cell.split("**").enumerate() {
                if i % 2 == 1 {
                    if let Some(n) = bold_numbers(run) {
                        numbers.extend(n);
                    }
                }
            }
            rows.push((key, numbers));
        }
        rows
    }

    /// **Story 23.7 (D-844, D-846): the genesis manifest lists the hybrid widths, the parameter set and context, and every D-846 limit, as `mechanisms.md`
    /// states them.** The widths and the two strings are read out of section 1.5, each limit out of its section 2 row (the founder half's one signature out of
    /// section 5 item 11), and compared with the manifest line of every network; `k1`'s two widths are the Ed25519 split of section 1.5's table.
    #[test]
    fn story_23_7_the_manifest_agrees_with_mechanisms_section_1_5() {
        let s15 = MECHANISMS.split("### 1.5 ").nth(1).expect("section 1.5").split("\n## 2. ").next().expect("its end");
        let row = |name: &str| s15.lines().find(|l| l.starts_with(&format!("| `{name}` |"))).unwrap_or_else(|| panic!("a {name} row in section 1.5"));
        let bold = |line: &str| bold_numbers(line.split("**").nth(1).expect("a bold value")).expect("a number")[0].to_string();
        let digits_after = |line: &str, what: &str| -> String {
            let rest = line.split(what).nth(1).unwrap_or_else(|| panic!("`{what}` in: {line}"));
            rest.trim_start_matches([' ', '(']).chars().take_while(char::is_ascii_digit).collect()
        };
        let after = |what: &str, until: char| s15.split(what).nth(1).unwrap_or_else(|| panic!("`{what}` in section 1.5")).split(until).next().expect("a value").to_string();
        let mut want: Vec<(String, String)> = [
            ("constant.CITY_KEY_BYTES", bold(row("HYBRID_KEY_BYTES"))),
            ("constant.CITY_SIGNATURE_BYTES", bold(row("HYBRID_SIGNATURE_BYTES"))),
            ("constant.K1_KEY_BYTES", digits_after(row("HYBRID_KEY_BYTES"), "`ed25519_pk")),
            ("constant.K1_SIGNATURE_BYTES", digits_after(row("HYBRID_SIGNATURE_BYTES"), "`ed25519_sig")),
            ("constant.HYBRID_SLH_DSA_PARAMETER_SET", after("**Parameter set:** ", ' ')),
            ("constant.HYBRID_CONTEXT", after("with the context string `", '`')),
        ]
        .map(|(n, v)| (n.to_string(), v))
        .to_vec();
        // The D-846 limits: each a section 2 row with its one number, and a `mechanisms.*` line of the manifest.
        let section2_rows: BTreeMap<String, Vec<u128>> = parse_section2().into_iter().collect();
        for limit in [
            "M3_BLOCK_FLOOR_BYTES",
            "TERM_SEAL_MAX_BYTES",
            "TERM_CHUNK_MAX_BYTES",
            "TERM_CHUNKS_PER_BLOCK",
            "REKEY_BATCH_MAX_ENTRIES",
            "REKEY_ITEM_MAX_BYTES",
            "REKEY_ITEMS_PER_BLOCK",
            "MAX_SIGNERS",
            "MAX_FOUNDATION_SIGNATURES",
            "MAX_CHECKPOINT_SIGNATURES",
        ] {
            let numbers = section2_rows.get(limit).unwrap_or_else(|| panic!("a {limit} row in section 2"));
            want.push((format!("mechanisms.{limit}"), join(numbers)));
        }
        // The one D-846 limit that is no section 2 row.
        assert!(MECHANISMS.contains("with exactly one signature (so a founder threshold above 1 can sign no re-key"), "section 5 item 11 states the founder half's count");
        want.push(("constant.REKEY_FOUNDER_SIGNATURES".to_string(), "1".to_string()));
        let mut problems = Vec::new();
        for network in NETWORKS {
            let inputs = Inputs::for_network(network);
            for (name, value) in &want {
                if inputs.get(name) != Some(value.as_str()) {
                    problems.push(format!("{}: {name} is {:?}, mechanisms.md says {value}", network_name(network), inputs.get(name)));
                }
            }
        }
        assert!(problems.is_empty(), "the genesis manifest and mechanisms.md disagree:\n{}", problems.join("\n"));
        assert_eq!(want.len(), 17);
    }

    /// The point of the story: D-72, D-75 and D-78 were three contradictions a manual pass found. Every row of the table is compared
    /// to its compiled constant, and a row that is in neither the map nor the explicit exemption list FAILS.
    #[test]
    fn section2_table_is_compared_row_by_row() {
        let rows = parse_section2();
        assert!(rows.len() >= 30, "the parser must have read the whole table ({} rows)", rows.len());
        let code: BTreeMap<&str, Vec<u128>> = section2().into_iter().collect();
        assert_eq!(code.len(), section2().len(), "a symbol is listed twice in section2()");
        let exempt: BTreeMap<&str, &str> = SECTION2_NOT_COMPARED.iter().copied().collect();
        let mut problems = Vec::new();
        for (key, numbers) in &rows {
            match (code.get(key.as_str()), exempt.get(key.as_str())) {
                (Some(_), Some(_)) => problems.push(format!("{key}: both compared and exempt")),
                (Some(want), None) => {
                    if want != numbers {
                        problems.push(format!("{key}: mechanisms.md says {numbers:?}, the code says {want:?}"));
                    }
                },
                (None, Some(reason)) => assert!(!reason.is_empty(), "{key}: an exemption needs its reason"),
                (None, None) => problems.push(format!("{key}: a row of mechanisms.md section 2 that no test names")),
            }
        }
        let keys: Vec<&str> = rows.iter().map(|(k, _)| k.as_str()).collect();
        for symbol in code.keys().chain(exempt.keys()) {
            if !keys.contains(symbol) {
                problems.push(format!("{symbol}: named by the test but not a row of mechanisms.md section 2 (renamed or removed?)"));
            }
        }
        assert!(problems.is_empty(), "mechanisms.md section 2 and the code disagree:\n{}", problems.join("\n"));
    }

    /// Story 17.23: the entries of `genesis/LAUNCHES`, in file order, as `(network name, nonce)`.
    fn launch_entries(text: &str) -> Result<Vec<(String, u64)>, String> {
        let mut out = Vec::new();
        for (i, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty() && !l.trim_start().starts_with('#')) {
            let mut w = line.split_whitespace();
            let (net, nonce) = (w.next(), w.next());
            let (Some(net), Some(nonce)) = (net, nonce) else { return Err(format!("line {}: not `<network> <nonce> ...`", i + 1)) };
            let nonce: u64 = nonce.parse().map_err(|_| format!("line {}: the nonce is not a u64", i + 1))?;
            out.push((net.to_string(), nonce));
        }
        Ok(out)
    }

    /// Story 17.23 (the three rules of the spec): per network the registry's nonces are strictly increasing (so none repeats), and the
    /// compiled nonce is the LAST entry. `compiled` is a parameter so the fixtures below can play a relaunch.
    fn check_launch_registry(text: &str, compiled: &dyn Fn(Network) -> u64) -> Result<(), String> {
        let entries = launch_entries(text)?;
        for network in NETWORKS {
            let name = network_name(network);
            let mine: Vec<u64> = entries.iter().filter(|(n, _)| n == name).map(|(_, v)| *v).collect();
            let Some(last) = mine.last() else { return Err(format!("{name}: no entry in genesis/LAUNCHES")) };
            if mine.windows(2).any(|w| w[0] >= w[1]) {
                return Err(format!("{name}: the registry's nonces are not strictly increasing ({mine:?}): a relaunch repeated an earlier nonce"));
            }
            if compiled(network) != *last {
                return Err(format!("{name}: the compiled launch nonce {} is not the registry's last entry {last}", compiled(network)));
            }
        }
        if let Some((n, _)) = entries.iter().find(|(n, _)| !NETWORKS.iter().any(|x| network_name(*x) == n)) {
            return Err(format!("unknown network `{n}` in genesis/LAUNCHES"));
        }
        Ok(())
    }

    fn registry() -> String {
        String::from_utf8(file("genesis/LAUNCHES")).expect("utf-8")
    }

    /// N1: the committed tree. Every network's compiled nonce is its last registry entry and the registry is strictly increasing; the manifest names it.
    #[test]
    fn launch_nonce_the_committed_tree_agrees_with_the_registry() {
        check_launch_registry(&registry(), &ConsensusConstants::agc_launch_nonce).expect("the registry and the compiled nonces agree");
        for network in NETWORKS {
            let inputs = Inputs::for_network(network);
            assert_eq!(inputs.get("launch.nonce"), Some(ConsensusConstants::agc_launch_nonce(network).to_string().as_str()), "{network}");
            assert!(inputs_text(network).contains("\nlaunch.nonce = "), "{network}: the manifest names the nonce");
        }
    }

    /// N2 and N3 and N4: a relaunch that repeats the nonce, bumps without a line, or appends a line without bumping, each fails.
    #[test]
    fn launch_nonce_a_relaunch_that_forgets_either_half_fails() {
        let committed = registry();
        let compiled = ConsensusConstants::agc_launch_nonce;
        // N2: a relaunch line that repeats the previous nonce (TestNet and LocalNet; MainNet is refused the same way).
        for network in NETWORKS {
            let repeated = format!("{committed}{} {} 2027-01-01 relaunch\n", network_name(network), compiled(network));
            let err = check_launch_registry(&repeated, &compiled).expect_err("a repeated nonce must fail");
            assert!(err.contains("not strictly increasing"), "{network}: {err}");
        }
        // N3: the constant bumped, no registry line.
        let err = check_launch_registry(&committed, &|n| compiled(n) + 1).expect_err("bumped, no line");
        assert!(err.contains("not the registry's last entry"), "{err}");
        // N4: a line appended, the constant not bumped.
        for network in NETWORKS {
            let appended = format!("{committed}{} {} 2027-01-01 relaunch\n", network_name(network), compiled(network) + 1);
            let err = check_launch_registry(&appended, &compiled).expect_err("a line without the bump");
            assert!(err.contains("not the registry's last entry"), "{network}: {err}");
        }
        // The right relaunch (both halves) passes.
        let right = format!("{committed}testnet {} 2027-01-01 relaunch\n", compiled(Network::TestNet) + 1);
        check_launch_registry(&right, &|n| compiled(n) + u64::from(n == Network::TestNet)).expect("a bump and a line pass");
        // A decreasing nonce is also refused.
        let lower = format!("{committed}testnet 0 2027-01-01 relaunch\n");
        assert!(check_launch_registry(&lower, &|n| if n == Network::TestNet { 0 } else { compiled(n) }).is_err());
    }

    /// A manifest differing only in `launch.nonce` has another digest, for every network.
    #[test]
    fn launch_nonce_moves_the_manifest_digest() {
        for network in NETWORKS {
            let base = Inputs::for_network(network);
            let mut other = base.clone();
            other.set("launch.nonce", &(ConsensusConstants::agc_launch_nonce(network) + 1).to_string());
            assert_ne!(base.digest(), other.digest(), "{network}");
        }
    }

    /// The comparison is real: a doc row with a wrong value, or an extra row, is caught by the same logic.
    #[test]
    fn section2_parser_reads_the_values_it_claims_to() {
        assert_eq!(bold_numbers("60 000 · 40 000 · 20 000 · 8 000 · 4 000"), Some(vec![60_000, 40_000, 20_000, 8_000, 4_000]));
        assert_eq!(bold_numbers("995 / 1000"), Some(vec![995, 1000]));
        assert_eq!(bold_numbers("1 of 1"), Some(vec![1, 1]));
        assert_eq!(bold_numbers("10 %"), Some(vec![10]));
        assert_eq!(bold_numbers("per network"), None);
        let rows = parse_section2();
        let get = |k: &str| rows.iter().find(|(key, _)| key == k).unwrap_or_else(|| panic!("no row {k}")).1.clone();
        assert_eq!(get("CITY_COUNT"), vec![28_414]);
        assert_eq!(get("AGC_BLOCKS_PER_EPOCH"), vec![43_200, 1_440, 10]); // Story 1.25 (21,600, 720, 10 at 120 s)
        assert_eq!(get("CITY_ID_BOUND"), vec![65_536]);
    }

    /// The circuit's city bound (`circuits/plonk/payment/params.go`, `CityBits`: a 16-bit decomposition, so a city id is below `2^CityBits`) is the table's `CITY_ID_BOUND`.
    #[test]
    fn the_circuits_city_id_bound_is_the_tables() {
        let line = PARAMS_GO.lines().find(|l| l.trim_start().starts_with("CityBits")).expect("params.go defines CityBits");
        let bits: u32 = line.split('=').nth(1).unwrap().split("//").next().unwrap().trim().parse().expect("a number");
        let table = section2().into_iter().find(|(k, _)| *k == "CITY_ID_BOUND").unwrap().1;
        assert_eq!(vec![1u128 << bits], table, "circuits/plonk/payment/params.go and mechanisms.md section 2 disagree on CITY_ID_BOUND");
    }

    /// ⭐ Jean's N9 (Story 16.24): a re-key needs the Foundation signer set and the founder checkpoint set to share no key (`RekeySameKeyBothRoles` would refuse
    /// every batch otherwise), and neither may be a genesis city key. Pinned per network from the compiled-in constants: a later change that makes the
    /// founder key "a copy of the Foundation key" fails here, before genesis, instead of silently ending re-keying.
    #[test]
    fn story_16_24_the_foundation_and_founder_key_sets_are_disjoint_per_network_and_from_the_city_keys() {
        for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
            // Story 23.4: the signer is a hybrid key, and "never re-used" is per half.
            let signer = genesis_signer_key(network);
            let (signer_ed, signer_slh) = phase1_math::key_halves(&signer);
            let signer_halves = [*signer_ed, *signer_slh];
            // Story 23.5: a founder key is a hybrid key too: no half of it is a half of the signer's.
            let founders: Vec<[u8; 32]> = ConsensusConstants::founder_checkpoint_keys(network)
                .iter()
                .flat_map(|k| {
                    let (ed, slh) = phase1_math::key_halves(k);
                    [*ed, *slh]
                })
                .collect();
            assert!(!founders.iter().any(|h| signer_halves.contains(h)), "{network:?}: a half of the Foundation signer is also a half of a founder checkpoint key");
            let cities = crate::chain_storage::city_keys::CityKeySet::frozen_for(network).expect("the frozen city key set");
            // Story 23.3: a city key is two halves, and "never re-used" is per half: every half of every genesis city key.
            let cities: std::collections::HashSet<[u8; 32]> = cities
                .iter()
                .flat_map(|k| {
                    let (ed, slh) = phase1_math::key_halves(k);
                    [*ed, *slh]
                })
                .collect();
            assert!(!signer_halves.iter().any(|h| cities.contains(h)), "{network:?}: a half of the Foundation signer is a genesis city key");
            for h in &founders {
                assert!(!cities.contains(h), "{network:?}: a half of a founder checkpoint key is a half of a genesis city key");
            }
        }
    }

    // ----------------------------------------------------------------------------------------------------------------
    // economy.md

    /// The first `**bold**` run on the first line that holds `anchor`, as digits.
    fn economy_number_after(anchor: &str) -> u128 {
        let line = ECONOMY.lines().find(|l| l.contains(anchor)).unwrap_or_else(|| panic!("economy.md has no line with {anchor:?}"));
        let after = &line[line.find(anchor).unwrap() + anchor.len()..];
        let digits: String = after.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit() || *c == ',').filter(char::is_ascii_digit).collect();
        digits.parse().unwrap_or_else(|_| panic!("no number after {anchor:?} in {line:?}"))
    }

    /// The emission constants against `docs/economy.md` sections 2, 3, 4 and 9, by parsing it (FR: "match economy.md exactly").
    #[test]
    fn the_emission_constants_equal_economy_md_as_parsed() {
        use phase1_math as p;
        // Section 2: factor 22 (Monero's rule: shift = factor - (target minutes - 1); at 60 s since Story 1.25 the shift IS the factor), the bound,
        // the tail, the target.
        let minutes = u128::from(tari_transaction_components::consensus::consensus_constants::AGC_TARGET_BLOCK_TIME / 60);
        assert_eq!(economy_number_after("EMISSION_SPEED_FACTOR_PER_MINUTE = "), u128::from(p::EMISSION_SHIFT) + minutes - 1, "the factor");
        assert_eq!(economy_number_after("EMISSION_SPEED_FACTOR_PER_MINUTE = "), 22, "D-11's factor does not move with the target");
        assert!(ECONOMY.contains(&format!("(MONEY_SUPPLY − already_generated) >> {}", p::EMISSION_SHIFT)), "the shift in the reward rule");
        assert!(ECONOMY.contains(&format!("{} AGC )", p::TAIL_REWARD / p::COIN)), "the tail in the reward rule");
        assert_eq!(economy_number_after("MONEY_SUPPLY = "), p::MONEY_SUPPLY / p::COIN, "MONEY_SUPPLY in whole AGC");
        let target = economy_number_after("block target = ");
        assert_eq!(target, u128::from(tari_transaction_components::consensus::consensus_constants::AGC_TARGET_BLOCK_TIME), "the block target");
        let blocks_a_year = economy_number_after("seconds          (");
        assert_eq!(blocks_a_year, 365 * 24 * 3600 / target, "blocks a year at the target");
        // Section 3: the reward at the start of each year the table names, computed block by block from the rule.
        let mut generated: u128 = 0;
        let mut start_of_year = Vec::new();
        for _year in 1..=23 {
            // The table rounds to the nearest whole AGC (year 10: 1,423.8 is written 1,424).
            start_of_year.push((p::block_reward(generated) + p::COIN / 2) / p::COIN);
            for _ in 0..blocks_a_year {
                generated += p::block_reward(generated);
            }
        }
        let section3 = {
            let from = ECONOMY.find("\n## 3. ").expect("section 3");
            let to = ECONOMY.find("\n## 4. ").expect("section 4");
            &ECONOMY[from..to]
        };
        let mut checked = 0;
        for line in section3.lines().filter(|l| l.starts_with("| ")) {
            let cells: Vec<&str> = line.split('|').collect();
            let Ok(year) = cells[1].replace('*', "").trim().parse::<usize>() else { continue };
            let digits: String = cells[2].chars().take_while(|c| *c != 'A').filter(char::is_ascii_digit).collect();
            let stated: u128 = if cells[2].contains("the tail") { p::TAIL_REWARD / p::COIN } else { digits.parse().expect("a reward") };
            assert_eq!(start_of_year[year - 1], stated, "economy.md section 3, year {year}");
            checked += 1;
        }
        assert_eq!(checked, 7, "the section 3 table has seven rows");
        // Section 3's headline, section 4's tail and its arithmetic.
        assert_eq!(start_of_year[0], 4_398, "the year-one headline (Story 1.25: 60 s; 8,796 at 120 s)");
        assert_eq!(start_of_year[22], 300, "year 23 is the first full year of tail");
        assert_eq!(economy_number_after("300 AGC per block, forever: "), p::TAIL_REWARD / p::COIN * blocks_a_year, "the tail a year");
        // Section 9: what is frozen at genesis, pinned to the artifacts.
        assert!(ECONOMY.contains(ROSTER_SHA256), "section 9 names the roster's sha256");
        assert!(ECONOMY.contains(&format!("{}…", &K_TABLE_SHA256[..16])), "section 9 names the k table's sha256 prefix");
        assert!(ECONOMY.contains("the 28,414-city roster") && ROSTER_LEN == 28_414, "section 9's roster size");
        assert!(ECONOMY.contains(&format!("({}/{} per epoch)", p::STEP_NUM, p::STEP_DEN)), "section 9's demurrage rate");
    }

    // ----------------------------------------------------------------------------------------------------------------
    // the artifacts

    /// Every artifact literal the manifest uses is the sha256 of its committed file, and equals the file's `.sha256`.
    #[test]
    fn every_artifact_literal_is_the_sha256_of_its_committed_file() {
        let rows: [(&str, &str, String); 7] = [
            ("reference/phase1-math/k_table.bin", "k_table", K_TABLE_SHA256.to_string()),
            ("circuits/plonk/vk/agc_payment.vk", "verification_key", GENESIS_VK_SHA256.to_string()),
            // Story 14.8a: the two-input key, the sixth artifact row.
            ("circuits/plonk/vk/agc_payment2.vk", "verification_key_two_input", GENESIS_VK_TWO_INPUT_SHA256.to_string()),
            ("Resources/city-zone-roster.csv", "roster", ROSTER_SHA256.to_string()),
            // Story 1.26 (D-843): the allocation inputs, the seventh artifact row.
            ("Resources/allocation-inputs-worldbank.csv", "allocation_inputs", ALLOCATION_INPUTS_SHA256.to_string()),
            ("reference/phase1-math/city_permutation.bin", "city_permutation", PERMUTATION_SHA256.to_string()),
            ("Resources/city-signing-keys.bin", "city_keys", city_keys::expected_sha256(Network::MainNet).to_string()),
        ];
        for (path, name, literal) in rows {
            assert_eq!(sha_of(path), literal, "{path}: the compiled literal is not the sha256 of the committed file");
            assert_eq!(committed_sha(&format!("{path}.sha256")), literal, "{path}.sha256 differs from the compiled literal");
            // And the manifest line IS that literal, for the network whose set it is.
            assert_eq!(
                Inputs::for_network(Network::MainNet).get(&format!("artifact.{name}.sha256")),
                Some(literal.as_str()),
                "{name}"
            );
        }
        let local = city_keys::expected_sha256(Network::LocalNet);
        assert_eq!(sha_of("Resources/city-signing-keys-localnet.bin"), local);
        assert_eq!(committed_sha("Resources/city-signing-keys-localnet.bin.sha256"), local);
        assert_eq!(Inputs::for_network(Network::LocalNet).get("artifact.city_keys.sha256"), Some(local));
        assert_ne!(local, city_keys::expected_sha256(Network::MainNet), "LocalNet has its own key table");
    }

    /// The manifest is canonical: sorted, LF, `name = value`, no timestamp, no path of this machine, and two builds give one text.
    #[test]
    fn the_manifest_is_canonical_and_deterministic() {
        for network in NETWORKS {
            let text = inputs_text(network);
            assert_eq!(text, inputs_text(network), "two renders, one text");
            assert!(text.is_ascii() || std::str::from_utf8(text.as_bytes()).is_ok());
            assert!(!text.contains('\r') && text.ends_with('\n'));
            let names: Vec<&str> = text.lines().map(|l| l.split(" = ").next().unwrap()).collect();
            let mut sorted = names.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(names, sorted, "{network:?}: sorted by name, each once");
            for line in text.lines() {
                assert_eq!(line.matches(" = ").count(), 1, "one `name = value` per line: {line}");
                assert!(!line.contains("/home/") && !line.contains("C:\\") && !line.contains("/tmp"), "no path of this machine: {line}");
            }
            assert_eq!(inputs_digest(network), Inputs::for_network(network).digest(), "the cache is the digest");
            assert!(text.contains("manifest.status = DRAFT [CANDIDATE]"), "the manifest says what it is");
        }
        assert!(inputs_text(Network::MainNet).contains("PLACEHOLDER"), "the placeholder city keys are loud on the manifest line (7.4b must see it)");
    }

    /// Story 19.2c (D-905 question 4). Wrong rule caught: the number read from a later entry (or from the process) into the manifest,
    /// so that scheduling Monero's version raise in a later entry would move the genesis id of a running chain.
    #[test]
    fn story_19_2c_a_later_entry_that_names_a_number_does_not_move_the_genesis_inputs() {
        use tari_transaction_components::consensus::ConsensusConstantsBuilder;
        for network in NETWORKS {
            let entry0 = ConsensusConstants::for_network_at_height(network, 0);
            let later = ConsensusConstantsBuilder::new(network)
                .with_effective_from_height(100)
                .with_randomx_v2_first_major_version(Some(17))
                .build();
            let v = vec![entry0.clone(), later];
            let at = |h: u64| ConsensusConstants::active_at_height(&v, h).expect("never empty");
            assert_eq!(at(99).randomx_v2_first_major_version(), None, "{network:?}");
            assert_eq!(at(100).randomx_v2_first_major_version(), Some(17), "{network:?}");

            // The manifest reads the entry at height 0, whatever a later entry says.
            let with_later = Inputs::for_network_with(network, at(0));
            let shipped = Inputs::for_network_with(network, &entry0);
            assert_eq!(with_later.digest(), shipped.digest(), "{network:?}");
            assert_eq!(constant_inputs(network, at(0)), constant_inputs(network, &entry0), "{network:?}");
            assert_eq!(shipped.get("constant.randomx_v2_first_major_version"), Some("none"), "{network:?}");
            assert_eq!(Inputs::for_network(network).get("constant.randomx_v2_first_major_version"), Some("none"), "{network:?}");
            assert!(Inputs::for_network(network).get("constant.RANDOMX_V2_FIRST_MAJOR_VERSION").is_none(), "{network:?}: the module constant left");
            // The shipped manifest is the one rendered from the entry at height 0 (review patch: the comparison above alone
            // compares entry 0 with itself; this one ties the shipped rendering to the height-0 entry).
            assert_eq!(
                Inputs::for_network(network).digest(),
                Inputs::for_network_with(network, &ConsensusConstants::for_network_at_height(network, 0)).digest(),
                "{network:?}"
            );

            // The line is a real input: an entry at height 0 that named a number would render it, and move G.
            let named = ConsensusConstantsBuilder::new(network).with_randomx_v2_first_major_version(Some(17)).build();
            let named_inputs = Inputs::for_network_with(network, &named);
            assert_eq!(named_inputs.get("constant.randomx_v2_first_major_version"), Some("17"), "{network:?}");
        }
    }

    #[test]
    fn the_three_networks_have_three_inputs_and_three_digests() {
        let digests: Vec<[u8; 32]> = NETWORKS.iter().map(|n| inputs_digest(*n)).collect();
        assert_ne!(digests[0], digests[1]);
        assert_ne!(digests[0], digests[2]);
        assert_ne!(digests[1], digests[2]);
    }

    #[test]
    fn carry_and_carried_digest_round_trip() {
        let d = [7u8; DIGEST_LEN];
        let carried = carry(b"text", &d);
        assert_eq!(carried.len(), 4 + DIGEST_LEN);
        assert_eq!(carried_digest(&carried), Some(d));
        assert_eq!(carried_digest(b"short"), None);
    }

    // ----------------------------------------------------------------------------------------------------------------
    // the committed files

    /// Every `name = value` line that is not the same in both texts: `name: committed <value>, the code renders <value>`.
    fn parted_lines(committed: &str, rendered: &str) -> Vec<String> {
        let map = |t: &'_ str| -> BTreeMap<String, String> {
            t.lines().map(|l| l.split_once(" = ").map_or((l.to_string(), String::new()), |(n, v)| (n.to_string(), v.to_string()))).collect()
        };
        let (old, new) = (map(committed), map(rendered));
        let show = |v: Option<&String>| v.map_or_else(|| "(no such line)".to_string(), |v| format!("`{v}`"));
        let mut names: Vec<&String> = old.keys().chain(new.keys()).collect();
        names.sort_unstable();
        names.dedup();
        let mut out: Vec<String> = names
            .into_iter()
            .filter(|n| old.get(*n) != new.get(*n))
            .map(|n| format!("{n}: committed {}, the code renders {}", show(old.get(n)), show(new.get(n))))
            .collect();
        if out.is_empty() && committed != rendered {
            out.push("no line differs by name and value: the order, a repeated line or the line endings do".to_string());
        }
        out
    }

    /// `AGC_GENESIS_WRITE=<dir>` writes the rendered files into `<dir>` instead of comparing (`genesis/build.sh` renders into a scratch
    /// directory and diffs; `genesis/render.sh` renders over `genesis/`). Unset, the committed files must equal the rendering byte for byte.
    #[test]
    fn the_committed_inputs_files_are_the_rendering() {
        // A compiled checkpoint list renders the same whatever its order or repeats.
        assert_eq!(
            super::compiled_checkpoints_line(&[(2, [2; 32]), (1, [1; 32]), (2, [2; 32])]),
            format!("1:{},2:{}", "01".repeat(32), "02".repeat(32))
        );
        // C4's refusal names the line: judged on a fixture, so it is seen to happen.
        assert_eq!(
            parted_lines("a = 1\nconstant.ROOT_WINDOW_LEN = 200\n", "a = 1\nconstant.ROOT_WINDOW_LEN = 201\n"),
            ["constant.ROOT_WINDOW_LEN: committed `200`, the code renders `201`"]
        );
        let write_to = std::env::var("AGC_GENESIS_WRITE").ok();
        for network in NETWORKS {
            let name = format!("MANIFEST.{}.inputs", network_name(network));
            let text = inputs_text(network);
            if let Some(dir) = &write_to {
                std::fs::create_dir_all(dir).expect("scratch dir");
                std::fs::write(format!("{dir}/{name}"), &text).expect("write");
            } else {
                let committed = String::from_utf8(file(&format!("genesis/{name}"))).expect("utf-8");
                // Story 17.24 (C4): the refusal NAMES each line that parts, so a moved constant is read off the failure.
                assert!(
                    committed == text,
                    "genesis/{name} is stale: an input moved. It is generated, never hand-edited: run `genesis/render.sh`, then re-pin the genesis hashes (Story 7.4a). \
                     The lines that part:\n  {}",
                    parted_lines(&committed, &text).join("\n  ")
                );
            }
        }
    }

    /// `genesis/MANIFEST.sha256` (`sha256sum -c genesis/MANIFEST.sha256`) lists the sha256 of every generated file and is current.
    #[test]
    fn manifest_sha256_lists_every_generated_file() {
        if std::env::var("AGC_GENESIS_WRITE").is_ok() {
            return; // rendering into a scratch directory: build.sh writes and checks MANIFEST.sha256 itself
        }
        let mut files: Vec<String> = NETWORKS.iter().map(|n| format!("MANIFEST.{}.inputs", network_name(*n))).collect();
        files.push("MANIFEST.derived".to_string());
        let mut want = String::new();
        for f in &files {
            want.push_str(&format!("{}  {f}\n", sha_of(&format!("genesis/{f}"))));
        }
        let have = String::from_utf8(file("genesis/MANIFEST.sha256")).expect("utf-8");
        assert_eq!(have, want, "genesis/MANIFEST.sha256 is stale: run `genesis/render.sh`");
    }
}
