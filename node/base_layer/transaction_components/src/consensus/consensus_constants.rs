// Copyright 2019. The Tari Project
//
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
// following conditions are met:
//
// 1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following
// disclaimer.
//
// 2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the
// following disclaimer in the documentation and/or other materials provided with the distribution.
//
// 3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote
// products derived from this software without specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
// INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
// DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
// SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
// SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
// WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE
// USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

use std::{
    collections::HashMap,
    ops::{Add, RangeInclusive},
};

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use tari_common::configuration::Network;
use tari_common_types::epoch::VnEpoch;
use tari_script::OpcodeVersion;
use tari_utilities::epoch_time::EpochTime;

use crate::{
    consensus::network::NetworkConsensus,
    tari_amount::MicroMinotari,
    tari_proof_of_work::{Difficulty, PowAlgorithm},
    transaction_components::{
        OutputFeaturesVersion,
        OutputType,
        RangeProofType,
        TransactionInputVersion,
        TransactionKernelVersion,
        TransactionOutputVersion,
    },
    weight::TransactionWeight,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockVersion {
    V0 = 0,
    V1 = 1,
    V2 = 2,
}

impl BlockVersion {
    pub fn from_u16(value: u16) -> Option<Self> {
        match value {
            0 => Some(BlockVersion::V0),
            1 => Some(BlockVersion::V1),
            2 => Some(BlockVersion::V2),
            _ => None,
        }
    }
}

impl TryFrom<u16> for BlockVersion {
    type Error = &'static str;

    fn try_from(value: u16) -> Result<Self, &'static str> {
        match value {
            0 => Ok(BlockVersion::V0),
            1 => Ok(BlockVersion::V1),
            2 => Ok(BlockVersion::V2),
            _ => Err("Unsupported blockchain version"),
        }
    }
}

impl From<BlockVersion> for u16 {
    fn from(value: BlockVersion) -> Self {
        match value {
            BlockVersion::V0 => 0,
            BlockVersion::V1 => 1,
            BlockVersion::V2 => 2,
        }
    }
}

/// This is the inner struct used to control all consensus values.
///
/// `struct_excessive_bools` is allowed rather than fixed: each bool is an independent consensus rule gated at its own
/// activation height, and they are read one at a time by unrelated validators. Folding them into a sub-struct or a
/// bitflag would change the serialised shape of `consensus_constants.json`, which
/// `the_previous_releases_json_shape_still_deserializes_with_pre_fork_defaults` deliberately pins so an upgrading
/// node can still read the file the previous release wrote.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConsensusConstants {
    /// The height at which these constants become effective
    effective_from_height: u64,
    /// The minimum maturity a coinbase utxo must have, in number of blocks
    coinbase_min_maturity: u64,
    /// Current version of the blockchain
    blockchain_version: BlockVersion,
    /// The blockchain version that are accepted. Values outside of this range will be rejected.
    valid_blockchain_version_range: RangeInclusive<u16>,
    /// The Future Time Limit (FTL) of the blockchain in seconds. This is the max allowable timestamp that is accepted.
    /// We suggest using T*N/20 where T = desired chain target time, and N = block_window
    future_time_limit: u64,
    /// When doing difficulty adjustments and FTL calculations this is the amount of blocks we look at
    /// <https://github.com/zawy12/difficulty-algorithms/issues/14>
    difficulty_block_window: u64,
    /// Maximum transaction weight used for the construction of new blocks.
    max_block_transaction_weight: u64,
    /// Maximum coinbases allowed in a block
    max_block_coinbase_count: u64,
    /// This is how many blocks we use to count towards the median timestamp to ensure the block chain timestamp moves
    /// forward
    median_timestamp_count: usize,
    /// This is the maximum age a Monero merge mined seed can be reused
    /// Monero forces a change every height mod 2048 blocks
    max_randomx_seed_height: u64,
    /// Monero Coinbases are unlimited in size, but we limited the extra field to only a certain bytes.
    max_extra_field_size: usize,
    /// This keeps track of the block split targets and which algo is accepted
    /// Ideally this should count up to 100. If this does not you will reduce your target time.
    proof_of_work: HashMap<PowAlgorithm, PowAlgorithmConstants>,
    /// This is to keep track of the value inside of the genesis block
    pre_mine_value: MicroMinotari,
    /// Transaction Weight params
    transaction_weight: TransactionWeight,
    /// Maximum byte size of TariScript
    max_script_byte_size: usize,
    /// Maximum byte size of encrypted data
    max_extra_encrypted_data_byte_size: usize,
    /// Range of valid transaction input versions
    input_version_range: RangeInclusive<TransactionInputVersion>,
    /// Range of valid transaction output (and features) versions
    output_version_range: OutputVersionRange,
    /// Range of valid transaction kernel versions
    kernel_version_range: RangeInclusive<TransactionKernelVersion>,
    /// An allowlist of output types
    permitted_output_types: Vec<OutputType>,
    /// The allowlist of range proof types
    permitted_range_proof_types: Vec<(OutputType, Vec<RangeProofType>)>,
    /// Coinbase outputs are allowed to have metadata, but it has the following length limit
    coinbase_output_features_extra_max_length: u32,
    /// Maximum number of token elements permitted in covenants
    max_covenant_length: u32,
    /// Epoch duration in blocks
    vn_epoch_length: u64,
    /// The min amount of micro Minotari to deposit for a registration transaction to be allowed onto the blockchain
    vn_registration_min_deposit_amount: MicroMinotari,
    /// The period that the registration funds are required to be locked up.
    vn_registration_lock_height: u64,
    /// The period after which the VNs will be reshuffled.
    vn_registration_shuffle_interval: VnEpoch,
    /// Maximum number of validator nodes activated initially
    /// (in the first epoch when we do not have any vns yet).
    vn_registration_max_vns_initial_epoch: u32,
    /// Maximum number of validator nodes activated in an epoch.
    vn_registration_max_vns_per_epoch: u32,
    /// Maximum number of validator nodes that can exit per epoch
    vn_registration_max_exits_per_epoch: u32,
    /// Bind the aux-chain merkle proof's branch length to the depth implied by the merge mining tag's chain count.
    /// False selects the pre-fork behaviour, where the branch length was unconstrained apart from the generic
    /// 32-element cap.
    ///
    /// `#[serde(default)]` because it is new relative to the last public release, so the previous run's JSON does
    /// not carry it. `false` is the pre-fork value, so a vector read back from an older file describes the rules
    /// that binary was really running.
    #[serde(default)]
    aux_chain_merkle_proof_depth_binding: bool,
    /// Accept only the canonical encoding of the merge mining `MerkleTreeParameters`, i.e. reject any varint that
    /// does not survive decode-then-re-encode (GHSA-3qmx-q9pv-f3m4, item 3). False selects the pre-fork decoder,
    /// which accepts non-canonical widths, a discarded nonce bit, unread high bits, and saturates an aux chain
    /// count of 256 onto 255.
    ///
    /// `#[serde(default)]` for the same reason as the three fields above: it is new in this release, so the
    /// previous run's JSON does not carry it, and `false` is what a file written by a pre-fork binary meant.
    #[serde(default)]
    strict_merkle_tree_parameter_decoding: bool,
    /// Derive the Monero coinbase prefix hash from raw coinbase prefix bytes carried in `pow_data`
    /// (GHSA-3qmx-q9pv-f3m4). False selects the pre-fork wire format, in which `pow_data` carried a Keccak sponge
    /// state that the sender chose and the verifier trusted.
    ///
    /// `#[serde(default)]` for the same reason as the fields above: it is new in this release, so the previous
    /// run's JSON does not carry it, and `false` is what a file written by a pre-fork binary meant.
    #[serde(default)]
    derive_monero_coinbase_hasher: bool,
    /// The cap (`M_MAX`) on the exponential same-algorithm proof of work backoff modifier (TIP-RFC-MT-0004).
    /// A value of `1` disables the backoff entirely (pre-fork behaviour), `32` is the RFC cap.
    ///
    /// Defaulted for the same reason as the two flags above, but *not* with a bare `#[serde(default)]`:
    /// `u64::default()` is `0`, which is not a value this field is ever allowed to hold. The pre-fork value is
    /// `POW_BACKOFF_DISABLED`, i.e. `1`. This field is absent from the JSON written by v5.6.0, the last public
    /// release and therefore the binary most nodes will be upgrading from.
    #[serde(default = "pow_backoff_disabled")]
    pow_backoff_cap: u64,
    /// Story 12.10 (M-3): which RandomX variant the verifier runs for the AGC heights this entry covers. One entry of the
    /// existing per-height vector, not a second table. Story 19.2c: the Monero header's `major_version` is judged
    /// against it only where `randomx_v2_first_major_version` names a number (no shipped entry does).
    ///
    /// `#[serde(default)]`: absent from older JSON, where it reads back as `RandomXv1`, the only variant that ever ran.
    #[serde(default)]
    pow_variant: PowVariant,
    /// Story 19.2c (D-905 question 4, amending D-215 item 4): the first Monero header `major_version` that names
    /// RandomX v2, for the AGC heights this entry covers; `None` on every shipped entry, at genesis, on every network.
    ///
    /// While it is `None` no header is refused for its `major_version`, whatever it is: the work is judged under the
    /// variant `pow_variant` schedules (RandomX v1 on every shipped entry), and a header whose work is not that work
    /// fails as bad work. When it is `Some(n)`, a header of major version `>= n` names v2 and one below names v1, and a
    /// header naming a variant other than `pow_variant` is refused by name (never a ban).
    ///
    /// ⛔ The number is set only from Monero's released fork code, in an AGC release that carries a verifier for what
    /// it names; never guessed, never copied from an unmerged pull request. It is not a genesis input past height 0:
    /// the genesis manifest reads the entry at height 0 only, so a later entry that sets it does not move G.
    ///
    /// `#[serde(default)]`: absent from older JSON, where it reads back as `None`.
    #[serde(default)]
    randomx_v2_first_major_version: Option<u64>,
}

/// The RandomX variant a height range verifies under (Story 12.10, M-3, D-215 item 4). Chosen per AGC-height range by the
/// constants vector; the Monero header's `major_version` (already in the header, 0 extra bytes) must name the same variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PowVariant {
    /// The RandomX that Monero runs today, and the only variant the verifier can run.
    #[default]
    RandomXv1,
    /// RandomX v2 (on Monero's stressnet). Scheduling it is possible; verifying under it needs a `randomx-rs` release that
    /// has it, so the verifier refuses it by name until then. Which Monero header `major_version` names it is
    /// `ConsensusConstants::randomx_v2_first_major_version` (Story 19.2c, D-905), `None` on every shipped entry: that
    /// number is set only from Monero's released fork code, in a release that carries a verifier for what it names;
    /// never guessed, never copied from an unmerged pull request.
    RandomXv2,
}

impl PowVariant {
    /// The name used in logs and refusals.
    pub fn name(&self) -> &'static str {
        match self {
            PowVariant::RandomXv1 => "RandomXv1",
            PowVariant::RandomXv2 => "RandomXv2",
        }
    }
}

/// The pre-TIP-RFC-MT-0004 value of `pow_backoff_cap`, used as its serde default so that a
/// `consensus_constants.json` written before the field existed reads back as the rules that binary was really
/// running rather than as `0`.
fn pow_backoff_disabled() -> u64 {
    POW_BACKOFF_DISABLED
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputVersionRange {
    pub outputs: RangeInclusive<TransactionOutputVersion>,
    pub features: RangeInclusive<OutputFeaturesVersion>,
    pub opcode: RangeInclusive<OpcodeVersion>,
}

/// All V0 for Inputs, Outputs + Features, Kernels
fn version_zero() -> (
    RangeInclusive<TransactionInputVersion>,
    OutputVersionRange,
    RangeInclusive<TransactionKernelVersion>,
) {
    let input_version_range = TransactionInputVersion::V0..=TransactionInputVersion::V0;
    let kernel_version_range = TransactionKernelVersion::V0..=TransactionKernelVersion::V0;
    let output_version_range = OutputVersionRange {
        outputs: TransactionOutputVersion::V0..=TransactionOutputVersion::V0,
        features: OutputFeaturesVersion::V0..=OutputFeaturesVersion::V0,
        opcode: OpcodeVersion::V0..=OpcodeVersion::V0,
    };

    (input_version_range, output_version_range, kernel_version_range)
}

/// This is a convenience struct to put all the info into a hashmap for each algorithm
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PowAlgorithmConstants {
    pub min_difficulty: Difficulty,
    pub max_difficulty: Difficulty,
    pub target_time: u64,
}

pub const MAINNET_PRE_MINE_VALUE: MicroMinotari = MicroMinotari((21_000_000_000 - 14_700_000_000) * 1_000_000);

/// The cap (`M_MAX`) on the exponential same-algorithm proof of work backoff modifier, as specified by
/// TIP-RFC-MT-0004. This must stay in sync with `tari_core::proof_of_work::MAX_POW_BACKOFF_MODIFIER`.
pub const POW_BACKOFF_CAP: u64 = 32;
/// A `pow_backoff_cap` of 1 disables the same-algorithm backoff, which is the pre-TIP-RFC-MT-0004 behaviour.
pub const POW_BACKOFF_DISABLED: u64 = 1;

/// The AGC block target, **60 s, frozen once** (D-805, Story 1.25; it was 120 s, Monero's interval, Story 1.8). Merge-mining does not pin AGC's
/// timing to Monero's (`docs/design.md` §2.5). With a single PoW algorithm in the map it is also the per-algorithm `target_time`, so the
/// difficulty adjustment aims every block at 60 s. `docs/economy.md` §2's "block target = 60 seconds" is parsed against it.
pub const AGC_TARGET_BLOCK_TIME: u64 = 60;

// Story 17.15 (D-828, D-829 A3, D-833; EA-2, DR-9): the two header limits of TestNet and MainNet, DERIVED. Both were inherited from Tari at a
// 120 s block and are wrong at 60 s. LocalNet keeps its own (`u64::MAX` seed age, 540 s). All private: the values are read through
// `ConsensusConstants`, where `docs/consensus-register.md` holds them.

// Monero's own rules, not AGC's: its RandomX seed changes every 2,048 Monero blocks, the new seed takes effect 64 blocks late, and its block
// target is 120 s.
const MONERO_SEED_EPOCH_BLOCKS: u64 = 2_048;
const MONERO_SEED_LAG_BLOCKS: u64 = 64;
const MONERO_TARGET_BLOCK_TIME: u64 = 120;

/// `max_randomx_seed_height` on TestNet and MainNet: **8,256** AGC blocks (D-829 A3) =
/// `2 x (2,048 Monero blocks x 120 s / 60 s) + 64`.
///
/// - `2,048 x 120 / 60 = 4,096` is how many AGC blocks pass, at both targets, while Monero uses one seed.
/// - The `2` is headroom for AGC blocks coming twice as fast as their target while a seed ages (or Monero's coming twice as slow).
/// - The `64` is Monero's seed lag, added as a margin of 64 AGC blocks. The register's more cautious figure counts the lag on top of
///   the seed's life, `(2,048 + 64) x 2 = 4,224`; the limit is 1.95 times that.
///
/// It binds only an honest miner: a key this chain has never seen has age 0 and passes (`check_seed_age`; register argument A10).
const AGC_MAX_RANDOMX_SEED_HEIGHT: u64 =
    2 * (MONERO_SEED_EPOCH_BLOCKS * MONERO_TARGET_BLOCK_TIME / AGC_TARGET_BLOCK_TIME) + MONERO_SEED_LAG_BLOCKS;

/// `future_time_limit` on TestNet and MainNet: **240 s** = `4 x AGC_TARGET_BLOCK_TIME` (D-833, which replaces D-829 A3's 300 s).
///
/// It is inside the external audit's "five block intervals or less": the limit plus one interval (300 s) stays under the difficulty
/// algorithm's solve-time cap (`LWMA_MAX_BLOCK_TIME_RATIO x` the target, 360 s), and Story 17.9's DR-9 bar holds in the lab: with 10 % of
/// blocks stamped at the limit the mean block time stays within 2 % of 60 s (`bench/difficulty_lab`, `[SIMULATION]`). At 300 s it did not
/// (62.04 s, DW-1230). The margin at 240 s is small, a few hundredths of a second.
/// Story 21.18: the number itself is `agc_constants`', which the wallet reads too; the product above is held at compile time.
const AGC_FUTURE_TIME_LIMIT: u64 = agc_constants::agc_future_time_limit(agc_constants::Network::MainNet);
const _: () = assert!(AGC_FUTURE_TIME_LIMIT == 4 * AGC_TARGET_BLOCK_TIME);
const _: () = assert!(agc_constants::agc_future_time_limit(agc_constants::Network::TestNet) == AGC_FUTURE_TIME_LIMIT);

/// The LWMA difficulty window, in blocks, on every AGC network: Tari's 45-block window (TIP-RFC-MT-0004's
/// shortened window, the rule Tari's networks ended on). This is the window Story 1.8 measured AGC's block timing
/// under and `docs/design.md` §2.5 / D-21 state ("Tari's LWMA over 45 blocks"); the epoch wall-clock figures there
/// (~732 h an epoch) are derived from it, so changing it invalidates them. ⭐ **Story 1.25 (D-805 §3): 90 blocks at 60 s**, so the window keeps its
/// 90 minutes; `docs/design.md` §2.5's epoch figures are re-derived at 60 s and 90 by `bench/block_timing/analysis/simulate.py`.
pub const AGC_DIFFICULTY_BLOCK_WINDOW: u64 = 90;

/// The per-block RISE CAP on the difficulty target, in permille, on every AGC network (Story 19.3; D-855, D-857 (a); register row
/// `AGC_DIFFICULTY_RISE_CAP_PERMILLE` and argument A31): the target a block must clear is at most `1.010` times (and may always rise by at
/// least one unit over) the target the window RECORDED for the parent, `max(floor(p x 1010 / 1000), p + 1)` in `u128`, applied to the
/// LWMA figure before the clamp and before the same-algorithm backoff modifier (`TargetDifficultyWindow::calculate_pair`). It BOUNDS the
/// climb a majority stamping median + 1 can force (DW-1912) by the length of a stay; it does not close DW-1912, does not bound DW-1305,
/// and lets a prepared launch miner run faster than schedule (D-857 (c), `docs/security/launch-security.md` Part E). No height gate, no
/// per-network value and no `ConsensusConstants` field: the window reads this constant in its constructor. A genesis input
/// (`constant.AGC_DIFFICULTY_RISE_CAP_PERMILLE`).
pub const AGC_DIFFICULTY_RISE_CAP_PERMILLE: u64 = 1_010;
const _: () = assert!(AGC_DIFFICULTY_RISE_CAP_PERMILLE > 1_000);

/// The mainnet RandomXM difficulty floor (Story 1.25, DW-30, D-816): `0.1 x 100 kH/s (the assumed launch hashrate) x AGC_TARGET_BLOCK_TIME`.
pub const AGC_MIN_DIFFICULTY_MAINNET: u64 = 600_000;
/// The assumed launch hashrate, in hashes a second, that [`AGC_MIN_DIFFICULTY_MAINNET`] is derived from (D-816; a stated assumption, not a measurement).
pub const AGC_ASSUMED_LAUNCH_HASHRATE: u64 = 100_000;

/// Sentinel activation height meaning "this fork has no scheduled height yet". `ConsensusConstantsBuilder::new`
/// skips entries gated on it, so unscheduled forks do not leak into test fixtures as if they were live rules.
pub const UNSCHEDULED_ACTIVATION_HEIGHT: u64 = u64::MAX;

// GHSA-3qmx-q9pv-f3m4: how big a Monero coinbase transaction prefix is allowed to be.
//
// From the activation height above, `MoneroPowData` carries the raw `version | unlock_time | inputs | outputs`
// consensus encoding of the Monero coinbase transaction (everything the Monero `transaction_prefix` contains except
// the extra field, which travels beside it and has its own `max_extra_field_size` bound). A peer chooses those
// bytes, so like the extra field they need a bound, or a single header could carry a megabyte.
//
// The bound is derived from what a Monero coinbase prefix can actually be, not picked round:
//
//   * fixed part, every VarInt taken at its widest 10-byte encoding rather than the 1-4 bytes real values use:
//     `version` (10) + `unlock_time` (10) + the input vector, which for a coinbase is always exactly one `TxIn::Gen`:
//     length (1) + tag (1) + `height` (10), + the output count VarInt (10). That is 42 bytes. The constant below is
//     held at 52 rather than 42: it is an upper bound and nothing but abuse lives in the 10 bytes of slack, so the
//     value is left where the fix shipped it instead of being tightened under a security fork.
//   * per output: `amount` VarInt (10) + target tag (1) + one-time public key (32) + view tag (1) = 44 bytes.
//   * output count: Monero itself enforces a 1,000 output limit on a coinbase transaction, so this bound sits exactly
//     on Monero's own limit and excludes no legitimate merge miner - including P2Pool, which pays every miner in its
//     PPLNS window straight out of the coinbase. A coinbase over it is one Monero would not have accepted in the first
//     place. It still leaves ~20 kB of headroom inside `PowData`'s 65,535-byte ceiling once the two merkle proofs (32
//     hashes each) and the extra field are accounted for.
//
// A real single-output coinbase prefix is under 60 bytes, i.e. the new format is *smaller* on the wire than the
// 203-byte sponge it replaces in the overwhelmingly common case. This number is only here to stop abuse.
const MONERO_COINBASE_PREFIX_FIXED_MAX_SIZE: usize = 52;
const MONERO_COINBASE_OUTPUT_MAX_SIZE: usize = 44;
const MONERO_COINBASE_MAX_OUTPUTS: usize = 1_000;
/// The largest Monero coinbase transaction prefix a `MoneroPowData` may carry (GHSA-3qmx-q9pv-f3m4). See the
/// derivation above.
pub const MAX_MONERO_COINBASE_PREFIX_SIZE: usize =
    MONERO_COINBASE_PREFIX_FIXED_MAX_SIZE + MONERO_COINBASE_MAX_OUTPUTS * MONERO_COINBASE_OUTPUT_MAX_SIZE;

/// `AGC_COINBASE_MATURITY` (Story 2.6a, D-41 item 6 as amended a second time on 2026-09-28): how many blocks late a
/// block's coinbase note enters the note tree in AGC's note model. **One number per network, for the chain's life,
/// genesis-frozen**: not a function of height. Tari's mainnet launch ramp (720, 540, 360, 180 at heights 0, 5,040,
/// 10,080 and 15,000, `coinbase_min_maturity` below) is **not** used, because a *decreasing* maturity makes later
/// blocks mature before earlier ones, an out-of-order queue that is a fork risk, for a launch-week benefit; the
/// longest value is held for life. The legacy `coinbase_min_maturity` and its ramp stay untouched until Story 2.6d
/// removes them with the Mimblewimble path.
///
/// Read through [`ConsensusConstants::agc_coinbase_maturity`]. Story 7.4 folds it into the network identity.
/// ⭐ **Story 1.25 (D-805 §3): 1,440 on mainnet, a day at 60 s** (720 at 120 s). Testnet's 6 and localnet's 2 are kept: test conveniences, not a time.
pub const AGC_COINBASE_MATURITY_MAINNET: u64 = 1_440;
/// [`AGC_COINBASE_MATURITY_MAINNET`], for testnet (kept at 6 by Story 1.25: a test convenience).
pub const AGC_COINBASE_MATURITY_TESTNET: u64 = 6;
/// [`AGC_COINBASE_MATURITY_MAINNET`], for localnet (kept at 2 by Story 1.25).
pub const AGC_COINBASE_MATURITY_LOCALNET: u64 = 2;

// `AGC_BLOCKS_PER_EPOCH` (Story 8.7a, D-89 section 2) lives in the `agc-constants` crate (Story 3.4, D-91 section 3,
// DW-205), which the wallet reads too. This file holds NO copy of the three values: `ConsensusConstants::agc_blocks_per_epoch`
// only maps the node's `Network` onto that crate's and calls it. `docs/mechanisms.md` section 2 is the definition site of
// the values.

/// The founder checkpoint key set (Story 4.3, D-18; **hybrid since Story 23.5, D-844**): the 64-byte hybrid public keys (`ed25519_pk (32) ‖
/// slh_pk (32)`, `docs/mechanisms.md` §1.5) whose signatures a node accepts on a checkpoint and on the founder half of a city re-key.
/// **Genesis-frozen, one set per network for the chain's life.** Read through [`ConsensusConstants::founder_checkpoint_keys`]. ⛔ **The
/// Ed25519 half was supplied by D-200 (founder, via `Public_keys/Mainnet_Keys/id_ed25519_checkpointKey.pub`):** `m` = 1 (D-18) and the key is
/// the founder's; the first 32 bytes below are that OpenSSH key's raw point, unchanged. ⛔ **The SLH-DSA half is a PLACEHOLDER**
/// (`SHA-256("AGC/v1/placeholder-founder-slh" ‖ network byte)`, a public hash used as a public key, for which nobody holds a secret), so
/// **no checkpoint and no founder half of a re-key can be made or verified on MainNet or TestNet until Story 23.8.** A key is a consensus
/// constant: changing one after launch is a hard fork.
pub const FOUNDER_CHECKPOINT_KEYS_MAINNET: &[[u8; 64]] = &[[
    // Ed25519 (the founder's checkpoint key, D-200)
    0x14, 0xf9, 0x82, 0x3f, 0x85, 0x2b, 0xe0, 0x89, 0x71, 0x3e, 0xb2, 0x56, 0x4a, 0x2c, 0xaa, 0x7f, 0xaf, 0x9d, 0x5f, 0x7d,
    0x1d, 0x36, 0xb1, 0xb0, 0x23, 0xf1, 0xa0, 0x92, 0x84, 0x82, 0xa8, 0x8c,
    // SLH-DSA placeholder (network byte 0xA5), until Story 23.8
    0x11, 0x73, 0x07, 0x9e, 0x1e, 0xda, 0x12, 0x98, 0x65, 0x34, 0x2b, 0x1d, 0xfd, 0x17, 0x02, 0x63, 0x4b, 0x92, 0x15, 0xfa,
    0xae, 0x0e, 0xd3, 0x66, 0x15, 0x08, 0x63, 0x01, 0x45, 0x94, 0x0d, 0xa8,
]];
/// **TestNet's own founder checkpoint key** (D-212 §5 item 2, the founder, 2026-10-22): its Ed25519 half is the raw point of
/// `Public_keys/Testnet_Keys/testnet_checkpoint_key.pub` (OpenSSH fingerprint `SHA256:ZZZMwx8mmr5xvINnGjBM7HN7dH8iGmofZgB2NHSXA0g`), 1-of-1; its
/// SLH-DSA half is the placeholder of TestNet's network byte (Story 23.5), until Story 23.8.
/// ⛔ Distinct from [`FOUNDER_CHECKPOINT_KEYS_MAINNET`]: a checkpoint key made for one network is not the other's. A genesis input.
pub const FOUNDER_CHECKPOINT_KEYS_TESTNET: &[[u8; 64]] = &[[
    // Ed25519 (TestNet's checkpoint key, D-212)
    0x25, 0x01, 0x43, 0x2d, 0x61, 0x91, 0x27, 0x10, 0x7a, 0x4a, 0x31, 0xe2, 0x9e, 0x00, 0x9c, 0xb4, 0x6a, 0x18, 0x0b, 0x3e,
    0x9b, 0x05, 0xd8, 0xe0, 0x10, 0x3e, 0xbc, 0x7d, 0xfa, 0xf2, 0x5f, 0x05,
    // SLH-DSA placeholder (network byte 0x14), until Story 23.8
    0xf0, 0xd5, 0x6d, 0xb9, 0xc5, 0xe2, 0xd1, 0x99, 0x39, 0x86, 0xa8, 0x36, 0xea, 0x6b, 0xef, 0x35, 0x06, 0xe9, 0xf4, 0xe8,
    0x52, 0x10, 0xed, 0x80, 0xd6, 0x7e, 0x87, 0x13, 0x51, 0xcc, 0x56, 0x61,
]];
/// [`FOUNDER_CHECKPOINT_KEYS_MAINNET`], for localnet. Tests build their own set; none is compiled in.
pub const FOUNDER_CHECKPOINT_KEYS_LOCALNET: &[[u8; 64]] = &[];

/// `m` of the founder checkpoint's `m`-of-`n` (D-18: **1** for the lean MVP; D-801: one key). The checkpoint verifier takes any `m` up to
/// `MAX_CHECKPOINT_SIGNATURES`, but ⛔ **raising this is not a change of constant and key set alone** (Story 23.5, D-846): a city re-key's founder half
/// carries exactly one signature, so a value above 1 does not build (a compile-time assertion in `tari_core`'s `foundation/rekey.rs`) until the re-key's
/// format changes too, a hard fork. Read through [`ConsensusConstants::founder_checkpoint_threshold`].
pub const FOUNDER_CHECKPOINT_THRESHOLD: usize = 1;

/// `H` of the checkpoint retirement rule (Story 4.4, D-202; `docs/security/launch-security.md` A.1/A.3): the mean per-block target difficulty
/// an epoch must reach for binding checkpoints to end by `R_a`: the 13th smallest (the upper median) of the last 24 epochs' means at or
/// above it, i.e. at least 12 of the 24 epochs at or above `H`. **A genesis-frozen
/// launch-day record, like `FOUNDER_COMPILED_CHECKPOINTS_*`:** A.3 measures it once on genesis day (`floor(D_M / 2)` of Monero's live
/// difficulty) and ships it as a one-line release, so it cannot be known now. ⭐ **Story 1.25: at AGC's 60 s against Monero's 120 s the A.3 formula is
/// `floor(D_M / 4)`** (half of Monero's hashrate, at a target half as long). Until then it is `u64::MAX`, which no epoch can reach,
/// so `R_a` never fires by itself and only `R_b` (block 7,650,100 at 60 s; 3,825,050 at 120 s) retires checkpoints; A.3 item 4's sanity check
/// (`10 * min_difficulty <= H`, `initial_difficulty < H`) holds trivially. **Replace on every network before genesis.**
pub const AGC_CHECKPOINT_RETIREMENT_H_MAINNET: u64 = u64::MAX;
/// [`AGC_CHECKPOINT_RETIREMENT_H_MAINNET`], for testnet.
pub const AGC_CHECKPOINT_RETIREMENT_H_TESTNET: u64 = u64::MAX;
/// [`AGC_CHECKPOINT_RETIREMENT_H_MAINNET`], for localnet.
pub const AGC_CHECKPOINT_RETIREMENT_H_LOCALNET: u64 = u64::MAX;

/// `T` of `launch-security.md` A.1: the main emission curve's lifetime total in atomic units (`already_generated` when the first tail
/// block starts). `R_b` is the first height at which `10 * already_generated >= 9 * T`. Pinned against the reference replay by
/// `reference/phase1-math/tests/emission.rs` (`the_checkpoint_retirement_deadline_first_holds_at_block_7_650_100`). Story 1.25: the 60 s schedule's
/// total (the 120 s total was 17,188,453,312,370,682,291, which is 402.8 AGC MORE: the 60 s curve is the lower one).
pub const AGC_MAIN_CURVE_TOTAL: u128 = 17_188_452_909_599_642_710;

/// The compiled-in checkpoint list (D-18: "a compiled-in checkpoint list for launch **plus** the runtime signature-verification
/// path"): `(height, block hash)` pairs a node trusts because they are in the binary, with no signature. Empty until a launch
/// block exists to name. Read through [`ConsensusConstants::founder_compiled_checkpoints`].
pub const FOUNDER_COMPILED_CHECKPOINTS_MAINNET: &[(u64, [u8; 32])] = &[];
/// [`FOUNDER_COMPILED_CHECKPOINTS_MAINNET`], for testnet.
pub const FOUNDER_COMPILED_CHECKPOINTS_TESTNET: &[(u64, [u8; 32])] = &[];
/// [`FOUNDER_COMPILED_CHECKPOINTS_MAINNET`], for localnet.
pub const FOUNDER_COMPILED_CHECKPOINTS_LOCALNET: &[(u64, [u8; 32])] = &[];

// The target time used by the difficulty adjustment algorithms, their target time is the target block interval * PoW
// algorithm count
impl ConsensusConstants {
    const MAINNET_MAX_WEIGHT_V1: u64 = 90_000;

    /// All consensus constants entries for a network, in the order they become effective.
    pub fn for_network(network: Network) -> Vec<Self> {
        match network {
            Network::LocalNet => ConsensusConstants::localnet(),
            Network::MainNet => ConsensusConstants::mainnet(),
            Network::TestNet => ConsensusConstants::testnet(),
        }
    }

    /// The single authoritative answer to "which constants are in force at `height`".
    ///
    /// This walks the vector in order and stops at the first entry that is not yet effective, which means a later
    /// entry always wins over an earlier one carrying the same or a higher effective height. That is the behaviour
    /// the node actually runs on, so every other consumer must agree with it. Selecting by "greatest effective
    /// height" instead is only equivalent while the vector is sorted, and a divergence there means two components
    /// disagreeing about the live rules. `activation_test` pins every consumer against this function.
    ///
    /// Returns `None` only for an empty slice. If no entry is effective yet the first is returned, matching the
    /// long standing behaviour of `ConsensusManager::consensus_constants`.
    pub fn active_at_height(constants: &[Self], height: u64) -> Option<&Self> {
        constants.get(Self::active_index_at_height(constants, height)?)
    }

    /// The index of the entry [`ConsensusConstants::active_at_height`] would select. Callers that need to look at the
    /// neighbouring entry - the coinbase maturity tranches do, to work out the previous maturity - must use this
    /// rather than searching the vector by value, so that there is only one definition of "active".
    pub fn active_index_at_height(constants: &[Self], height: u64) -> Option<usize> {
        if constants.is_empty() {
            return None;
        }
        let mut active = 0;
        for (index, c) in constants.iter().enumerate() {
            if c.effective_from_height > height {
                break;
            }
            active = index;
        }
        Some(active)
    }

    /// True if these constants carry the same rules as `other`, ignoring the height they become effective from.
    ///
    /// This answers "are these two rule sets the same", *not* "is consensus unchanged". Comparing the entries
    /// selected at a single height is not sufficient to conclude the latter: moving an activation height can leave
    /// the same entry selected at that height while changing which entry applies over the range the height moved
    /// across. A caller asking about consensus must therefore evaluate this at every effective height of both
    /// vectors, not only at the tip - see `ConsensusConstantsTracker::check_for_changes`.
    ///
    /// Note also that `effective_from_height` is not purely descriptive: header sync compares it against the block
    /// height to decide when to refresh the permitted algorithms, difficulty window and backoff cap, and the coinbase
    /// maturity tranches do arithmetic on it. It is excluded here only because the *selection* already accounts for
    /// it, and only for callers that sweep the breakpoints as described above.
    pub fn has_same_rules_as(&self, other: &Self) -> bool {
        let mut this = self.clone();
        let mut that = other.clone();
        this.effective_from_height = 0;
        that.effective_from_height = 0;
        this == that
    }

    pub fn for_network_at_height(network: Network, height: u64) -> Self {
        let versions = Self::for_network(network);
        Self::active_at_height(&versions, height)
            .expect("There is always at least one consensus version")
            .clone()
    }

    /// The height at which these constants become effective
    pub fn effective_from_height(&self) -> u64 {
        self.effective_from_height
    }

    /// The min height maturity a coinbase utxo must have.
    pub fn coinbase_min_maturity(&self) -> u64 {
        self.coinbase_min_maturity
    }

    /// Current version of the blockchain.
    pub fn blockchain_version(&self) -> BlockVersion {
        self.blockchain_version
    }

    /// Returns the valid blockchain version range
    pub fn valid_blockchain_version_range(&self) -> &RangeInclusive<u16> {
        &self.valid_blockchain_version_range
    }

    /// This returns the FTL (Future Time Limit) for blocks, as of the system clock.
    /// Any block with a timestamp greater than this is rejected.
    pub fn ftl(&self) -> EpochTime {
        // Timestamp never negative
        self.ftl_at(EpochTime::from(Utc::now().timestamp() as u64))
    }

    /// Story 19.7: the FTL as of `now`, the clock handed in: `now + future_time_limit`. It reads no clock. [`Self::ftl`] is this at the
    /// system clock, and the header check (`check_timestamp_ftl`) takes its `now` from its caller.
    pub fn ftl_at(&self, now: EpochTime) -> EpochTime {
        now.as_u64().saturating_add(self.future_time_limit).into()
    }

    /// This returns the FTL(Future Time Limit) for blocks
    /// Any block with a timestamp greater than this is rejected.
    /// This function returns the FTL as a UTC datetime
    // converting u64 to i64 is okay as the future time limit is the hundreds so way below u32 even
    #[allow(clippy::cast_possible_wrap)]
    pub fn ftl_as_time(&self) -> DateTime<Utc> {
        Utc::now().add(Duration::seconds(self.future_time_limit as i64))
    }

    /// Story 17.24: the Future Time Limit itself, in seconds, without a clock (the genesis manifest carries it, `genesis_manifest.rs`).
    pub fn future_time_limit_seconds(&self) -> u64 {
        self.future_time_limit
    }

    /// Monero Coinbases are unlimited in size, but we limited the extra field to only a certain bytes.
    pub fn max_extra_field_size(&self) -> usize {
        self.max_extra_field_size
    }

    /// When doing difficulty adjustments and FTL calculations this is the amount of blocks we look at.
    pub fn difficulty_block_window(&self) -> u64 {
        self.difficulty_block_window
    }

    /// Maximum transaction weight used for the construction of new blocks.
    pub fn max_block_transaction_weight(&self) -> u64 {
        self.max_block_transaction_weight
    }

    /// Maximum block coinbases used for construction of new blocks.
    pub fn max_block_coinbase_count(&self) -> u64 {
        self.max_block_coinbase_count
    }

    pub fn coinbase_output_features_extra_max_length(&self) -> u32 {
        self.coinbase_output_features_extra_max_length
    }

    /// The amount of PoW algorithms used by the Tari chain.
    pub fn pow_algo_count(&self) -> u64 {
        self.proof_of_work.len() as u64
    }

    // Should only be used in tests
    pub fn set_pow_target_block_interval(&mut self, pow_algo: PowAlgorithm, target_time: u64) {
        if let Some(v) = self.proof_of_work.get_mut(&pow_algo) {
            v.target_time = target_time;
        }
    }

    /// The target time used by the difficulty adjustment algorithms, their target time is the target block interval /
    /// algo block percentage
    pub fn pow_target_block_interval(&self, pow_algo: PowAlgorithm) -> u64 {
        match self.proof_of_work.get(&pow_algo) {
            Some(v) => v.target_time,
            _ => 0,
        }
    }

    /// This is how many blocks we use to count towards the median timestamp to ensure the block chain moves forward.
    pub fn median_timestamp_count(&self) -> usize {
        self.median_timestamp_count
    }

    /// The maximum serialized byte size of TariScript
    pub fn max_script_byte_size(&self) -> usize {
        self.max_script_byte_size
    }

    /// The maximum serialized byte size of TariScript
    pub fn max_extra_encrypted_data_byte_size(&self) -> usize {
        self.max_extra_encrypted_data_byte_size
    }

    /// This is the min initial difficulty that can be requested for the pow
    pub fn min_pow_difficulty(&self, pow_algo: PowAlgorithm) -> Difficulty {
        match self.proof_of_work.get(&pow_algo) {
            Some(v) => v.min_difficulty,
            _ => Difficulty::min(),
        }
    }

    /// This will return the value of the genesis block pre-mine
    pub fn pre_mine_value(&self) -> MicroMinotari {
        self.pre_mine_value
    }

    pub fn max_pow_difficulty(&self, pow_algo: PowAlgorithm) -> Difficulty {
        match self.proof_of_work.get(&pow_algo) {
            Some(v) => v.max_difficulty,
            _ => Difficulty::min(),
        }
    }

    /// The maximum age a Monero merge mined seed can be reused
    pub fn max_randomx_seed_height(&self) -> u64 {
        self.max_randomx_seed_height
    }

    /// Gets the transaction weight parameters to calculate the weight of a transaction
    pub fn transaction_weight_params(&self) -> &TransactionWeight {
        &self.transaction_weight
    }

    /// The range of acceptable transaction input versions
    pub fn input_version_range(&self) -> &RangeInclusive<TransactionInputVersion> {
        &self.input_version_range
    }

    /// The range of acceptable transaction output and features versions
    pub fn output_version_range(&self) -> &OutputVersionRange {
        &self.output_version_range
    }

    /// The range of acceptable transaction kernel versions
    pub fn kernel_version_range(&self) -> &RangeInclusive<TransactionKernelVersion> {
        &self.kernel_version_range
    }

    /// Returns the permitted OutputTypes
    pub fn permitted_output_types(&self) -> &[OutputType] {
        &self.permitted_output_types
    }

    /// Returns the permitted range proof types
    pub fn permitted_range_proof_types(&self) -> &[(OutputType, Vec<RangeProofType>)] {
        &self.permitted_range_proof_types
    }

    /// The maximum permitted token length of all covenants. A value of 0 is equivalent to disabling covenants.
    pub fn max_covenant_length(&self) -> u32 {
        self.max_covenant_length
    }

    pub fn validator_node_registration_shuffle_interval(&self) -> VnEpoch {
        self.vn_registration_shuffle_interval
    }

    pub fn validator_node_registration_min_deposit_amount(&self) -> MicroMinotari {
        self.vn_registration_min_deposit_amount
    }

    pub fn validator_node_registration_min_lock_height(&self) -> u64 {
        self.vn_registration_lock_height
    }

    /// Returns the current epoch from the given height
    pub fn block_height_to_epoch(&self, height: u64) -> VnEpoch {
        // Every network's consensus constants define a non-zero epoch length.
        VnEpoch(
            height
                .checked_div(self.vn_epoch_length)
                .expect("vn_epoch_length must be non-zero"),
        )
    }

    /// Returns the block height of the start of the given epoch
    pub fn epoch_to_block_height(&self, epoch: VnEpoch) -> u64 {
        epoch.as_u64().saturating_mul(self.vn_epoch_length)
    }

    pub fn vn_registration_max_vns_initial_epoch(&self) -> u32 {
        self.vn_registration_max_vns_initial_epoch
    }

    pub fn vn_registration_max_vns_per_epoch(&self) -> u32 {
        self.vn_registration_max_vns_per_epoch
    }

    pub fn vn_registration_max_exits_per_epoch(&self) -> u32 {
        self.vn_registration_max_exits_per_epoch
    }

    pub fn epoch_length(&self) -> u64 {
        self.vn_epoch_length
    }

    /// Story 12.10: the RandomX variant this entry verifies under.
    pub fn pow_variant(&self) -> PowVariant {
        self.pow_variant
    }

    /// Story 19.2c (D-905): the first Monero header `major_version` that names RandomX v2 for this entry's heights, or
    /// `None` (every shipped entry): then no header is refused for its `major_version`. See the field.
    pub fn randomx_v2_first_major_version(&self) -> Option<u64> {
        self.randomx_v2_first_major_version
    }

    pub fn current_permitted_pow_algos(&self) -> Vec<PowAlgorithm> {
        self.proof_of_work.keys().copied().collect()
    }

    /// True once the aux-chain merkle proof's branch length must equal the length an honest proof for the
    /// independently derived leaf position in a tree of `number_of_chains` leaves would have. False below the fork
    /// height selects the pre-fork behaviour, which accepted any branch length up to the generic cap.
    pub fn aux_chain_merkle_proof_depth_binding(&self) -> bool {
        self.aux_chain_merkle_proof_depth_binding
    }

    /// True once `MerkleTreeParameters::from_varint` must accept only the canonical encoding of the parameters a
    /// varint decodes to, which makes the decoding injective (GHSA-3qmx-q9pv-f3m4, item 3). False below the fork
    /// height selects the pre-fork decoder that validated the historical chain, which accepts several distinct
    /// varints per parameter set.
    pub fn strict_merkle_tree_parameter_decoding(&self) -> bool {
        self.strict_merkle_tree_parameter_decoding
    }

    /// True once Monero merge-mining `pow_data` carries the raw coinbase transaction prefix, from which the
    /// verifier derives the coinbase Keccak state itself (GHSA-3qmx-q9pv-f3m4).
    ///
    /// False below the fork height selects the pre-fork wire format, in which `pow_data` carried a serialized
    /// Keccak sponge: 200 bytes of state plus `offset`, `rate` and `mode`, all attacker chosen. Because the
    /// 200 bytes are the whole sponge, an attacker could solve `buffer = target_state XOR extra XOR padding` and
    /// reproduce any real Monero block's coinbase prefix hash under an extra field carrying their own merge mining
    /// tag - one XOR, no search - and so mint blocks at that block's difficulty for free. Tari gated this on a fork
    /// height because it is a wire-format change and its history carries the old format. AGC has no history, so
    /// every AGC network turns it on from height 0 (Story 2.2); the `false` mode survives only for hand-built
    /// constants vectors in tests.
    pub fn derive_monero_coinbase_hasher(&self) -> bool {
        self.derive_monero_coinbase_hasher
    }

    /// The first height in `constants` at which the derived Monero coinbase prefix hash is in force, or
    /// [`UNSCHEDULED_ACTIVATION_HEIGHT`] if no entry ever turns it on.
    ///
    /// This is what the deep reorg anchor keys on. Derived from the constants vector rather than declared as a
    /// separate per-network constant, so it cannot go stale: whatever height the entry that carries the rule is
    /// scheduled at *is* the activation height, by construction. The vector is sorted by effective height
    /// (`active_at_height` relies on that), so the first match is the earliest.
    pub fn derived_monero_coinbase_activation_height(constants: &[ConsensusConstants]) -> u64 {
        constants
            .iter()
            .find(|c| c.derive_monero_coinbase_hasher)
            .map_or(UNSCHEDULED_ACTIVATION_HEIGHT, |c| c.effective_from_height)
    }

    /// The cap on the exponential same-algorithm proof of work backoff modifier (TIP-RFC-MT-0004). `1` disables the
    /// backoff.
    pub fn pow_backoff_cap(&self) -> u64 {
        self.pow_backoff_cap
    }

    /// `AGC_COINBASE_MATURITY` of `network` (Story 2.6a, D-41 item 6): the one number of blocks, for the chain's life,
    /// by which block `h`'s coinbase note enters the note tree late (at height `h + M`). 1,440 mainnet (Story 1.25; 720 at 120 s), 6 testnet, 2
    /// localnet. It takes a network and **no height and no constants entry**, so it cannot ramp, and a constants
    /// vector cannot disagree with itself about it. Independent of the legacy `coinbase_min_maturity`.
    pub const fn agc_coinbase_maturity(network: Network) -> u64 {
        match network {
            Network::MainNet => AGC_COINBASE_MATURITY_MAINNET,
            Network::TestNet => AGC_COINBASE_MATURITY_TESTNET,
            Network::LocalNet => AGC_COINBASE_MATURITY_LOCALNET,
        }
    }

    /// `AGC_BLOCKS_PER_EPOCH` of `network` (Story 8.7a, D-89 §2): the one number of blocks in an epoch, for the chain's life.
    /// 43,200 mainnet (equal to `phase1_math::BLOCKS_PER_EPOCH`, by test), 1,440 testnet, 10 localnet (Story 1.25), all read from the
    /// `agc-constants` crate. It takes a network and **no height and no constants entry**, so it cannot ramp, and a constants
    /// vector cannot disagree with itself about it.
    pub const fn agc_blocks_per_epoch(network: Network) -> u64 {
        // CONSUMED from the shared crate, never copied (D-91 section 3's load-bearing half).
        agc_constants::agc_blocks_per_epoch(match network {
            Network::MainNet => agc_constants::Network::MainNet,
            Network::TestNet => agc_constants::Network::TestNet,
            Network::LocalNet => agc_constants::Network::LocalNet,
        })
    }

    /// **Story 17.23 (D-828/D-829 A7): the launch nonce**, a genesis input (`launch.nonce` in `genesis/MANIFEST.<network>.inputs`), NOT a
    /// `mechanisms.md` section 2 constant. A relaunch of a network MUST change it, so the relaunch has another `G`, another chain prefix and
    /// another first leaf, and no payment or signature of the earlier launch verifies on it. 1 for every network at this story (the first launch);
    /// MainNet's is a placeholder until Story 7.4b. Every relaunch also appends a line to `genesis/LAUNCHES`; a test checks the two agree.
    pub const fn agc_launch_nonce(network: Network) -> u64 {
        match network {
            Network::MainNet | Network::TestNet | Network::LocalNet => 1,
        }
    }

    /// **Story 9.12 (D-204 P-2): the depth a first release's sync must reach** (`agc_constants::agc_first_release_depth`): 1,440 on
    /// mainnet since Story 1.25 (720 at 120 s), which is `MAX_REWIND_DEPTH` (a node test pins it). A network and no height, the `agc_blocks_per_epoch` shape.
    pub const fn agc_first_release_depth(network: Network) -> u64 {
        agc_constants::agc_first_release_depth(match network {
            Network::MainNet => agc_constants::Network::MainNet,
            Network::TestNet => agc_constants::Network::TestNet,
            Network::LocalNet => agc_constants::Network::LocalNet,
        })
    }

    /// The founder checkpoint key set of `network` (Story 4.3, D-18). Takes a network and **no height and no constants entry**
    /// (the `agc_coinbase_maturity` shape, D-89 §2), so it cannot ramp. Empty means no checkpoint can ever verify.
    pub const fn founder_checkpoint_keys(network: Network) -> &'static [[u8; 64]] {
        match network {
            Network::MainNet => FOUNDER_CHECKPOINT_KEYS_MAINNET,
            Network::TestNet => FOUNDER_CHECKPOINT_KEYS_TESTNET,
            Network::LocalNet => FOUNDER_CHECKPOINT_KEYS_LOCALNET,
        }
    }

    /// `m` of the founder checkpoint of `network` (D-18: 1). No height, no constants entry.
    pub const fn founder_checkpoint_threshold(_network: Network) -> usize {
        FOUNDER_CHECKPOINT_THRESHOLD
    }

    /// `H` of the checkpoint retirement rule for `network` (Story 4.4, D-202). No height, no constants entry. See
    /// [`AGC_CHECKPOINT_RETIREMENT_H_MAINNET`] for why it is a placeholder.
    pub const fn agc_checkpoint_retirement_h(network: Network) -> u64 {
        match network {
            Network::MainNet => AGC_CHECKPOINT_RETIREMENT_H_MAINNET,
            Network::TestNet => AGC_CHECKPOINT_RETIREMENT_H_TESTNET,
            Network::LocalNet => AGC_CHECKPOINT_RETIREMENT_H_LOCALNET,
        }
    }

    /// The compiled-in checkpoint list of `network` (Story 4.3, D-18). No height, no constants entry.
    pub const fn founder_compiled_checkpoints(network: Network) -> &'static [(u64, [u8; 32])] {
        match network {
            Network::MainNet => FOUNDER_COMPILED_CHECKPOINTS_MAINNET,
            Network::TestNet => FOUNDER_COMPILED_CHECKPOINTS_TESTNET,
            Network::LocalNet => FOUNDER_COMPILED_CHECKPOINTS_LOCALNET,
        }
    }

    /// ⭐ **Story 17.21 (D-828, `test-list7` only): the environment variable that schedules the test-only seventh list.** Compiled only under the feature,
    /// so a default build does not even name it.
    #[cfg(feature = "test-list7")]
    const TEST_LIST7_HEIGHT_ENV: &'static str = "AGC_LOCALNET_LIST7_HEIGHT";

    /// The variable's name, as a function (not a `pub const`: the consensus register's scan lists every `pub const` of this file as a constant that needs a row, and this is a
    /// LocalNet test switch, not a constant; Story 17.23's verification found that red, DW-1209).
    #[cfg(feature = "test-list7")]
    pub const fn test_list7_height_env() -> &'static str {
        Self::TEST_LIST7_HEIGHT_ENV
    }

    /// The activation height an environment value gives: `Ok(None)` for no value, `Ok(Some(H))` for a `u64` of at least 1, `Err` for anything else
    /// (a start-up refusal on LocalNet, before a database opens). Pure, so a test needs no process environment.
    #[cfg(feature = "test-list7")]
    pub fn parse_test_list7_height(value: Option<&str>) -> Result<Option<u64>, String> {
        match value {
            None => Ok(None),
            Some(v) => match v.parse::<u64>() {
                Ok(h) if h >= 1 => Ok(Some(h)),
                _ => Err(format!("{} must be a height of at least 1, got {v:?}", Self::TEST_LIST7_HEIGHT_ENV)),
            },
        }
    }

    /// **LocalNet's schedule with the test-only seventh list from `height`**: `entries` (version 0 only, `0..=0`) followed by a clone of the last entry
    /// that is effective from `height` and names version 1 (`1..=1`). Nothing else differs between the two entries.
    #[cfg(feature = "test-list7")]
    pub fn with_test_list7_at(mut entries: Vec<Self>, height: u64) -> Vec<Self> {
        let mut v1 = entries.last().expect("a LocalNet entry").clone();
        v1.effective_from_height = height;
        v1.valid_blockchain_version_range = 1..=1;
        entries.push(v1);
        entries
    }

    /// [`ConsensusConstants::localnet`] with the seventh list scheduled at `height`, whatever the environment says (tests; the node reads the variable).
    #[cfg(feature = "test-list7")]
    pub fn localnet_with_test_list7(height: u64) -> Vec<Self> {
        let mut base = Self::localnet();
        base.truncate(1);
        Self::with_test_list7_at(base, height)
    }

    /// ⭐ **Story 19.13b (D-834, `localnet-free-difficulty` only): the environment variable that arms the test-only free-difficulty profile of LocalNet.** Compiled only under the
    /// feature, so a default build does not even name it.
    #[cfg(feature = "localnet-free-difficulty")]
    const FREE_DIFFICULTY_ENV: &'static str = "AGC_LOCALNET_FREE_DIFFICULTY";

    /// The variable's name, as a function (not a `pub const`: the consensus register's scan lists every `pub const` of this file as a constant that needs a row, and this is a
    /// LocalNet test switch, not a constant; DW-1209).
    #[cfg(feature = "localnet-free-difficulty")]
    pub const fn free_difficulty_env() -> &'static str {
        Self::FREE_DIFFICULTY_ENV
    }

    /// Whether an environment value switches the profile on: `Ok(false)` for no value, `Ok(true)` for exactly `1`, `Err` for anything else (a start-up refusal on LocalNet,
    /// before a database opens). Pure, so a test needs no process environment.
    #[cfg(feature = "localnet-free-difficulty")]
    pub fn parse_free_difficulty(value: Option<&str>) -> Result<bool, String> {
        match value {
            None => Ok(false),
            Some("1") => Ok(true),
            Some(v) => Err(format!("{} must be exactly 1 (or unset), got {v:?}", Self::FREE_DIFFICULTY_ENV)),
        }
    }

    /// **The free-difficulty profile**: in every entry of `entries` the `RandomXM` bounds become `min = Difficulty::min()` and `max = Difficulty::max()`. Nothing else of an
    /// entry changes (not its target time, window, future-time limit, backoff or flags).
    #[cfg(feature = "localnet-free-difficulty")]
    pub fn with_free_difficulty(mut entries: Vec<Self>) -> Vec<Self> {
        for entry in &mut entries {
            let target_time = entry.pow_target_block_interval(PowAlgorithm::RandomXM);
            entry.proof_of_work.insert(PowAlgorithm::RandomXM, PowAlgorithmConstants {
                min_difficulty: Difficulty::min(),
                max_difficulty: Difficulty::max(),
                target_time,
            });
        }
        entries
    }

    /// LocalNet's schedule with the free-difficulty profile on, whatever the environment says (tests; the node reads the variable).
    #[cfg(feature = "localnet-free-difficulty")]
    pub fn localnet_free_difficulty() -> Vec<Self> {
        Self::with_free_difficulty(Self::localnet_default_entries())
    }

    /// LocalNet's schedule for an environment `value` of the free-difficulty switch. A build without the feature ignores `value` and never reads the variable (the default
    /// schedule of today); with it, `Some("1")` gives the profile and an invalid value is ignored here (the start gate refuses it, as for the seventh list). The profile is applied to
    /// the single entry BEFORE the seventh-list branch of [`localnet`](Self::localnet), so `with_test_list7_at` (which clones the last entry) carries it into its second entry.
    #[cfg_attr(not(feature = "localnet-free-difficulty"), allow(unused_variables))]
    pub fn localnet_with_switch(value: Option<&str>) -> Vec<Self> {
        let entries = Self::localnet_default_entries();
        #[cfg(feature = "localnet-free-difficulty")]
        if let Ok(true) = Self::parse_free_difficulty(value) {
            return Self::with_free_difficulty(entries);
        }
        entries
    }

    pub fn localnet() -> Vec<Self> {
        #[cfg(feature = "localnet-free-difficulty")]
        let consensus_constants =
            // `var_os`, lossy, as the start gate reads it: a value that is not UTF-8 is a string that is not `1`, not "unset".
            Self::localnet_with_switch(std::env::var_os(Self::FREE_DIFFICULTY_ENV).map(|v| v.to_string_lossy().into_owned()).as_deref());
        #[cfg(not(feature = "localnet-free-difficulty"))]
        let consensus_constants = Self::localnet_with_switch(None);
        #[cfg(feature = "test-list7")]
        if let Ok(Some(height)) = Self::parse_test_list7_height(std::env::var(Self::TEST_LIST7_HEIGHT_ENV).ok().as_deref()) {
            return Self::with_test_list7_at(consensus_constants, height);
        }
        consensus_constants
    }

    /// LocalNet's single default entry, as a schedule (the constants of today; no environment is read).
    fn localnet_default_entries() -> Vec<Self> {
        // AGC (Story 2.2): one algorithm, RandomX merge-mined with Monero, at the settled 60 s target (D-805). AGC has no
        // history, so the rules Tari gated behind an activation height are settled from height 0 on a single entry:
        // the RandomXM GHSA-3qmx-q9pv-f3m4 fixes are on, and the same-algorithm backoff is off (cap 1).
        let mut algos = HashMap::new();
        algos.insert(PowAlgorithm::RandomXM, PowAlgorithmConstants {
            min_difficulty: Difficulty::min(),
            max_difficulty: Difficulty::min(),
            target_time: AGC_TARGET_BLOCK_TIME,
        });
        let (input_version_range, output_version_range, kernel_version_range) = version_zero();
        let consensus_constants = vec![ConsensusConstants {
            effective_from_height: 0,
            coinbase_min_maturity: 2,
            blockchain_version: BlockVersion::V0,
            valid_blockchain_version_range: 0..=0,
            future_time_limit: agc_constants::agc_future_time_limit(agc_constants::Network::LocalNet),
            difficulty_block_window: AGC_DIFFICULTY_BLOCK_WINDOW,
            max_block_transaction_weight: ConsensusConstants::MAINNET_MAX_WEIGHT_V1,
            max_block_coinbase_count: 1000,
            median_timestamp_count: 11,
            max_randomx_seed_height: u64::MAX,
            max_extra_field_size: 200,
            proof_of_work: algos,
            pre_mine_value: 0.into(),
            transaction_weight: TransactionWeight::latest(),
            max_script_byte_size: 512,
            max_extra_encrypted_data_byte_size: 240,
            input_version_range,
            output_version_range,
            kernel_version_range,
            permitted_output_types: OutputType::all(),
            permitted_range_proof_types: Self::all_range_proof_types(),
            max_covenant_length: 100,
            vn_epoch_length: 10,
            vn_registration_min_deposit_amount: MicroMinotari(1000),
            vn_registration_lock_height: 0,
            vn_registration_shuffle_interval: VnEpoch(100),
            coinbase_output_features_extra_max_length: 256,
            vn_registration_max_vns_initial_epoch: 50,
            vn_registration_max_vns_per_epoch: 10,
            vn_registration_max_exits_per_epoch: 5,
            // AGC is a fresh chain (no history to grandfather), so the RandomXM GHSA-3qmx-q9pv-f3m4 fixes apply
            // from genesis, and the backoff is disabled entirely.
            aux_chain_merkle_proof_depth_binding: true,
            strict_merkle_tree_parameter_decoding: true,
            derive_monero_coinbase_hasher: true,
            pow_backoff_cap: POW_BACKOFF_DISABLED,
            pow_variant: PowVariant::RandomXv1,
            randomx_v2_first_major_version: None,
        }];
        consensus_constants
    }

    /// AGC's testnet (D-20; forked from Tari's Esmeralda testnet schedule, Story 2.1). ⛔ FR3: no premine, no
    /// founder reward -- `pre_mine_value` is zeroed below regardless of what Tari's Esmeralda carried.
    ///
    /// Story 2.2 collapses the PoW set to RandomXM alone at the settled 60 s target (D-805), and AGC has no history, so
    /// the schedule's activation tranches (RandomXT/Cuckaroo additions, TIP-004 backoff, the GHSA-3qmx-q9pv-f3m4
    /// fork) are gone: one entry, all RandomXM rules on from genesis. The emission curve is Tari's, unchanged;
    /// re-parameterising it to AGC's own schedule (D-10, D-11, `docs/economy.md`) is Story 2.3, not this one.
    #[allow(clippy::too_many_lines)]
    pub fn testnet() -> Vec<Self> {
        let mut algos = HashMap::new();
        algos.insert(PowAlgorithm::RandomXM, PowAlgorithmConstants {
            min_difficulty: Difficulty::from_u64(60_000).expect("valid difficulty"),
            max_difficulty: Difficulty::max(),
            target_time: AGC_TARGET_BLOCK_TIME,
        });

        let (input_version_range, output_version_range, kernel_version_range) = version_zero();
        let consensus_constants = vec![ConsensusConstants {
            effective_from_height: 0,
            coinbase_min_maturity: 6,
            blockchain_version: BlockVersion::V0,
            valid_blockchain_version_range: 0..=0,
            future_time_limit: AGC_FUTURE_TIME_LIMIT,
            difficulty_block_window: AGC_DIFFICULTY_BLOCK_WINDOW,
            max_block_transaction_weight: 127_795,
            max_block_coinbase_count: 1000,
            median_timestamp_count: 11,
            max_randomx_seed_height: AGC_MAX_RANDOMX_SEED_HEIGHT,
            max_extra_field_size: 200,
            proof_of_work: algos,
            pre_mine_value: MicroMinotari(0), // FR3: no premine on any AGC network (Story 2.1)
            transaction_weight: TransactionWeight::v1(),
            max_script_byte_size: 512,
            max_extra_encrypted_data_byte_size: 256,
            input_version_range,
            output_version_range,
            kernel_version_range,
            permitted_output_types: Self::current_permitted_output_types(),
            permitted_range_proof_types: Self::current_permitted_range_proof_types(),
            max_covenant_length: 0,
            vn_epoch_length: 80, // 15s per block * 80 ±= 20 mins
            vn_registration_min_deposit_amount: MicroMinotari(0),
            vn_registration_lock_height: 0,
            vn_registration_shuffle_interval: VnEpoch(100),
            coinbase_output_features_extra_max_length: 256,
            vn_registration_max_vns_initial_epoch: 0,
            vn_registration_max_vns_per_epoch: 0,
            vn_registration_max_exits_per_epoch: 0,
            // Story 2.2: AGC has no history, so the RandomXM GHSA-3qmx-q9pv-f3m4 fixes apply from genesis and the
            // backoff is disabled.
            aux_chain_merkle_proof_depth_binding: true,
            strict_merkle_tree_parameter_decoding: true,
            derive_monero_coinbase_hasher: true,
            pow_backoff_cap: POW_BACKOFF_DISABLED,
            pow_variant: PowVariant::RandomXv1,
            randomx_v2_first_major_version: None,
        }];

        consensus_constants
    }

    #[allow(clippy::too_many_lines)]
    pub fn mainnet() -> Vec<Self> {
        let difficulty_block_window = AGC_DIFFICULTY_BLOCK_WINDOW;
        let mut algos = HashMap::new();
        algos.insert(PowAlgorithm::RandomXM, PowAlgorithmConstants {
            // ⭐ Story 1.25 (DW-30, D-816): AGC's own floor, never Tari's 12,000,000. The bound (D-21, `docs/design.md` §2.5) is
            // `min_difficulty <= 0.1 x launch hashrate x target`; the room assumes a launch hashrate of 100 kH/s (5-10 desktop machines; no large
            // pool assumed on day one; Monero's whole network is about 5-7.5 GH/s in 2026), so 0.1 x 100,000 x 60 = 600,000. A floor too low costs
            // only fast blocks until the LWMA window fills; a floor too high stretches epoch 1 (by about 29 h at the equilibrium at 60 s (41 h at 120 s), 10x at 10x).
            min_difficulty: Difficulty::from_u64(AGC_MIN_DIFFICULTY_MAINNET).expect("valid difficulty"),
            max_difficulty: Difficulty::max(),
            target_time: AGC_TARGET_BLOCK_TIME,
        });
        let (input_version_range, output_version_range, kernel_version_range) = version_zero();
        let con_1 = ConsensusConstants {
            effective_from_height: 0,
            coinbase_min_maturity: 720,
            blockchain_version: BlockVersion::V0,
            valid_blockchain_version_range: 0..=0,
            future_time_limit: AGC_FUTURE_TIME_LIMIT,
            difficulty_block_window,
            max_block_transaction_weight: ConsensusConstants::MAINNET_MAX_WEIGHT_V1,
            max_block_coinbase_count: 1000,
            median_timestamp_count: 11,
            max_randomx_seed_height: AGC_MAX_RANDOMX_SEED_HEIGHT,
            max_extra_field_size: 200,
            proof_of_work: algos,
            pre_mine_value: MicroMinotari(0), // FR3: no premine on any AGC network (Story 2.1)
            transaction_weight: TransactionWeight::v1(),
            max_script_byte_size: 512,
            max_extra_encrypted_data_byte_size: 256,
            input_version_range,
            output_version_range,
            kernel_version_range,
            permitted_output_types: Self::current_permitted_output_types(),
            permitted_range_proof_types: Self::current_permitted_range_proof_types(),
            max_covenant_length: 0,
            vn_epoch_length: 60,
            vn_registration_min_deposit_amount: MicroMinotari(0),
            vn_registration_lock_height: 0,
            vn_registration_shuffle_interval: VnEpoch(100),
            coinbase_output_features_extra_max_length: 256,
            vn_registration_max_vns_initial_epoch: 0,
            vn_registration_max_vns_per_epoch: 0,
            vn_registration_max_exits_per_epoch: 0,
            // Story 2.2: AGC has no history, so the RandomXM GHSA-3qmx-q9pv-f3m4 fixes apply from genesis and the
            // backoff is disabled.
            aux_chain_merkle_proof_depth_binding: true,
            strict_merkle_tree_parameter_decoding: true,
            derive_monero_coinbase_hasher: true,
            pow_backoff_cap: POW_BACKOFF_DISABLED,
            pow_variant: PowVariant::RandomXv1,
            randomx_v2_first_major_version: None,
        };
        // Tari's launch ramp for the *legacy* coinbase maturity is inherited unchanged (D-117: kept under its own name and pinned).
        // AGC's own maturity is decided: one number for the chain's life, `agc_coinbase_maturity` (Story 2.6a, D-41).
        let mut con_2 = con_1.clone();
        con_2.coinbase_min_maturity = 540; // 18 hours
        con_2.effective_from_height = 30 * 24 * 7; // 1 week
        let mut con_3 = con_2.clone();
        con_3.coinbase_min_maturity = 360;
        con_3.effective_from_height = 30 * 24 * 7 * 2; // 2 weeks
        let mut con_4 = con_3.clone();
        con_4.effective_from_height = 15_000;
        con_4.coinbase_min_maturity = 180; // 6 hours

        vec![con_1, con_2, con_3, con_4]
    }

    fn current_permitted_output_types() -> Vec<OutputType> {
        vec![OutputType::Coinbase, OutputType::Standard, OutputType::Burn]
    }

    fn current_permitted_range_proof_types() -> Vec<(OutputType, Vec<RangeProofType>)> {
        vec![
            (OutputType::Standard, vec![RangeProofType::BulletProofPlus]),
            (OutputType::Coinbase, vec![
                RangeProofType::BulletProofPlus,
                RangeProofType::RevealedValue,
            ]),
            (OutputType::Burn, vec![RangeProofType::BulletProofPlus]),
            (OutputType::ValidatorNodeRegistration, vec![
                RangeProofType::BulletProofPlus,
            ]),
            (OutputType::CodeTemplateRegistration, vec![
                RangeProofType::BulletProofPlus,
            ]),
            (OutputType::SidechainCheckpoint, vec![RangeProofType::BulletProofPlus]),
            (OutputType::SidechainProof, vec![RangeProofType::BulletProofPlus]),
            (OutputType::ValidatorNodeExit, vec![RangeProofType::BulletProofPlus]),
        ]
    }

    fn all_range_proof_types() -> Vec<(OutputType, Vec<RangeProofType>)> {
        vec![
            (OutputType::Standard, RangeProofType::all()),
            (OutputType::Coinbase, RangeProofType::all()),
            (OutputType::Burn, RangeProofType::all()),
            (OutputType::ValidatorNodeRegistration, RangeProofType::all()),
            (OutputType::CodeTemplateRegistration, RangeProofType::all()),
            (OutputType::SidechainCheckpoint, RangeProofType::all()),
            (OutputType::SidechainProof, RangeProofType::all()),
            (OutputType::ValidatorNodeExit, RangeProofType::all()),
        ]
    }
}

/// Class to create custom consensus constants
pub struct ConsensusConstantsBuilder {
    consensus: ConsensusConstants,
}

impl ConsensusConstantsBuilder {
    /// Starts from the constants that are actually live on `network` today.
    ///
    /// Entries gated on an unscheduled activation height (a `u64::MAX` placeholder, such as TIP-RFC-MT-0004 until a
    /// real height is chosen) are skipped, so that fixtures keep exercising the rules the network is really running.
    /// Once a placeholder is replaced by a real height the corresponding entry is picked up automatically.
    ///
    /// The chosen entry is normalised to `effective_from_height = 0`, because the result is normally used as a
    /// single entry constants vector. Lookups that filter on the effective height rather than falling back to the
    /// first entry - `get_maturity_tranches`, and therefore `total_tokens_spendable_at_height` and the chain balance
    /// validator - find nothing at all in a one element vector whose only entry is effective at `u64::MAX`.
    pub fn new(network: Network) -> Self {
        let all = NetworkConsensus::from(network).create_consensus_constants();
        let mut consensus = all
            .iter()
            .rev()
            .find(|c| c.effective_from_height != UNSCHEDULED_ACTIVATION_HEIGHT)
            .or_else(|| all.last())
            .expect("Empty consensus constants")
            .clone();
        consensus.effective_from_height = 0;
        Self { consensus }
    }

    pub fn clear_proof_of_work(mut self) -> Self {
        self.consensus.proof_of_work = HashMap::new();
        self
    }

    pub fn add_proof_of_work(mut self, proof_of_work: PowAlgorithm, constants: PowAlgorithmConstants) -> Self {
        self.consensus.proof_of_work.insert(proof_of_work, constants);
        self
    }

    pub fn with_coinbase_lockheight(mut self, height: u64) -> Self {
        self.consensus.coinbase_min_maturity = height;
        self
    }

    pub fn with_max_script_byte_size(mut self, byte_size: usize) -> Self {
        self.consensus.max_script_byte_size = byte_size;
        self
    }

    pub fn with_max_block_transaction_weight(mut self, weight: u64) -> Self {
        self.consensus.max_block_transaction_weight = weight;
        self
    }

    pub fn with_consensus_constants(mut self, consensus: ConsensusConstants) -> Self {
        self.consensus = consensus;
        self
    }

    pub fn with_max_randomx_seed_height(mut self, height: u64) -> Self {
        self.consensus.max_randomx_seed_height = height;
        self
    }

    pub fn with_pre_mine_value(mut self, value: MicroMinotari) -> Self {
        self.consensus.pre_mine_value = value;
        self
    }

    pub fn with_permitted_output_types(mut self, permitted_output_types: Vec<OutputType>) -> Self {
        self.consensus.permitted_output_types = permitted_output_types;
        self
    }

    pub fn with_permitted_range_proof_types(
        mut self,
        permitted_range_proof_types: Vec<(OutputType, Vec<RangeProofType>)>,
    ) -> Self {
        self.consensus.permitted_range_proof_types = permitted_range_proof_types;
        self
    }

    pub fn with_blockchain_version(mut self, version: BlockVersion) -> Self {
        self.consensus.blockchain_version = version;
        self
    }

    pub fn with_valid_blockchain_version_range(mut self, range: RangeInclusive<u16>) -> Self {
        self.consensus.valid_blockchain_version_range = range;
        self
    }

    /// Sets the cap on the exponential same-algorithm PoW backoff modifier (TIP-RFC-MT-0004). Pass
    /// [`POW_BACKOFF_DISABLED`] to switch the backoff off.
    ///
    /// # Panics
    ///
    /// Panics if `cap` is not a power of two in `1..=POW_BACKOFF_CAP`. A cap outside that range would make the
    /// penalty and the LWMA's de-normalisation disagree.
    pub fn with_pow_backoff_cap(mut self, cap: u64) -> Self {
        assert!(
            cap > 0 && cap.is_power_of_two() && cap <= POW_BACKOFF_CAP,
            "pow_backoff_cap must be a power of two in 1..={POW_BACKOFF_CAP}, but {cap} was given"
        );
        self.consensus.pow_backoff_cap = cap;
        self
    }

    /// Sets the LWMA difficulty block window.
    pub fn with_difficulty_block_window(mut self, block_window: u64) -> Self {
        self.consensus.difficulty_block_window = block_window;
        self
    }

    /// Sets the height from which these constants become effective.
    pub fn with_effective_from_height(mut self, height: u64) -> Self {
        self.consensus.effective_from_height = height;
        self
    }

    // Story 19.9 (D-834, D-912 reading A): the three GHSA-3qmx-q9pv-f3m4 setters
    // (`with_derive_monero_coinbase_hasher`, `with_strict_merkle_tree_parameter_decoding`,
    // `with_aux_chain_merkle_proof_depth_binding`) are deleted. The three flags stay in the constants, the genesis
    // manifest and the register, true on every entry of every network; no builder can set one false.

    /// Choose the RandomX variant for this entry (Story 12.10). For building a constants *vector* by hand.
    pub fn with_pow_variant(mut self, variant: PowVariant) -> Self {
        self.consensus.pow_variant = variant;
        self
    }

    /// Name the first Monero `major_version` that names RandomX v2 for this entry (Story 19.2c, D-905). For building a
    /// constants *vector* by hand. `Some(n)` beside `pow_variant == RandomXv1` is legal: the number is the day Monero's
    /// header names v2, and the entry that schedules v2 is a later one. Set only from Monero's released fork code.
    pub fn with_randomx_v2_first_major_version(mut self, first: Option<u64>) -> Self {
        self.consensus.randomx_v2_first_major_version = first;
        self
    }

    pub fn build(self) -> ConsensusConstants {
        self.consensus
    }
}


// Story 2.2 (mine with Monero RandomX only): Tari's `activation_test` module is replaced. AGC has no history, so
// every rule Tari gated behind an activation height is settled from genesis: the RandomXM GHSA-3qmx-q9pv-f3m4 fixes
// are on and the same-algorithm backoff is off. There are no Cuckaroo, RandomXT or TIP-004 forks left to pin, so what remains is the set of
// invariants the single RandomXM entry must satisfy on each of AGC's three networks.
#[cfg(test)]
mod activation_test {
    use tari_common::configuration::Network;

    use super::*;

    // AGC keeps three of Tari's six networks (D-20).
    const ALL_NETWORKS: [Network; 3] = [Network::LocalNet, Network::TestNet, Network::MainNet];

    /// The authoritative lookup, shared with `ConsensusManager::consensus_constants` and the node's consensus
    /// constants tracker. Calling the real function rather than copying it means these tests also guard changes to
    /// it.
    fn runtime_lookup(constants: &[ConsensusConstants], height: u64) -> &ConsensusConstants {
        ConsensusConstants::active_at_height(constants, height).expect("never empty")
    }

    /// The in-order walk only agrees with "the entry with the greatest effective height" while the vector is sorted.
    #[test]
    fn constants_vectors_are_sorted_by_effective_height() {
        for network in ALL_NETWORKS {
            let constants = ConsensusConstants::for_network(network);
            for pair in constants.windows(2) {
                let (a, b) = (pair.first().expect("windows(2)"), pair.get(1).expect("windows(2)"));
                assert!(
                    a.effective_from_height <= b.effective_from_height,
                    "{network} consensus constants are out of order: {} then {}",
                    a.effective_from_height,
                    b.effective_from_height
                );
            }
        }
    }

    /// `for_network_at_height` picks the greatest effective height while `ConsensusManager` walks in order. Those
    /// two can only agree while the vector is sorted, and a disagreement means two nodes applying different rules
    /// depending on which lookup they happened to use.
    #[test]
    fn the_two_constants_lookups_agree_at_every_boundary() {
        for network in ALL_NETWORKS {
            let constants = ConsensusConstants::for_network(network);
            let mut heights = vec![0u64, 1, u64::MAX - 1, u64::MAX];
            for c in &constants {
                heights.push(c.effective_from_height.saturating_sub(1));
                heights.push(c.effective_from_height);
                heights.push(c.effective_from_height.saturating_add(1));
            }
            for height in heights {
                assert_eq!(
                    ConsensusConstants::for_network_at_height(network, height),
                    *runtime_lookup(&constants, height),
                    "{network} lookups disagree at height {height}"
                );
            }
        }
    }

    /// AGC accepts Monero-merge-mined RandomX only (FR9, D-8): the per-network PoW map holds exactly `RandomXM`, at
    /// every height, on every network. There is no disabled-but-present path for Sha3x, RandomXT or Cuckaroo.
    #[test]
    fn the_pow_map_holds_only_randomxm() {
        for network in ALL_NETWORKS {
            for constants in ConsensusConstants::for_network(network) {
                assert_eq!(
                    constants.current_permitted_pow_algos(),
                    vec![PowAlgorithm::RandomXM],
                    "{network} permits an algorithm other than RandomXM"
                );
            }
        }
    }

    /// The block target is 60 s (D-805, Story 1.25; 120 s from Story 1.8 before it), and with a single algorithm it
    /// is both the per-algorithm `target_time` and the block interval the difficulty adjustment aims at. Pinned as a literal too.
    #[test]
    fn the_block_target_is_the_story_1_8_settled_value() {
        for network in ALL_NETWORKS {
            for constants in ConsensusConstants::for_network(network) {
                assert_eq!(
                    constants.pow_target_block_interval(PowAlgorithm::RandomXM),
                    AGC_TARGET_BLOCK_TIME,
                    "{network}: RandomXM target time drifted from the constant"
                );
                assert_eq!(constants.pow_target_block_interval(PowAlgorithm::RandomXM), 60, "{network}: the target is 60 s (D-805)");
            }
        }
    }

    /// AGC has no history to grandfather, so the three RandomXM rules from GHSA-3qmx-q9pv-f3m4 apply from genesis
    /// (height 0) on every network.
    #[test]
    fn the_randomxm_advisory_rules_apply_from_genesis() {
        for network in ALL_NETWORKS {
            let genesis = ConsensusConstants::for_network_at_height(network, 0);
            assert!(
                genesis.aux_chain_merkle_proof_depth_binding(),
                "{network}: depth binding off at genesis"
            );
            assert!(
                genesis.strict_merkle_tree_parameter_decoding(),
                "{network}: strict decoding off at genesis"
            );
            assert!(
                genesis.derive_monero_coinbase_hasher(),
                "{network}: derived coinbase hasher off at genesis"
            );
        }
    }

    /// The three GHSA-3qmx-q9pv-f3m4 rules must hold on *every* entry, not only at genesis: a later entry that
    /// switched one off would silently reopen the pre-fork Monero parsing from its height onward, and would also
    /// make the flags non-monotone, which `check_min_block_difficulty`'s `max(tip, claimed height)` lookup relies on.
    #[test]
    fn the_randomxm_advisory_rules_hold_on_every_entry() {
        for network in ALL_NETWORKS {
            for (index, constants) in ConsensusConstants::for_network(network).iter().enumerate() {
                assert!(
                    constants.aux_chain_merkle_proof_depth_binding(),
                    "{network} entry {index}: depth binding off"
                );
                assert!(
                    constants.strict_merkle_tree_parameter_decoding(),
                    "{network} entry {index}: strict decoding off"
                );
                assert!(
                    constants.derive_monero_coinbase_hasher(),
                    "{network} entry {index}: derived coinbase hasher off"
                );
            }
        }
    }

    /// Story 1.25 (DW-30, D-816): the mainnet difficulty floor is AGC's own, derived from a STATED launch hashrate under D-21's bound
    /// (`min_difficulty <= 0.1 x launch hashrate x target`), and never Tari's 12,000,000 again. Testnet keeps 60,000 (one machine, about 10 kH/s).
    #[test]
    fn the_mainnet_difficulty_floor_is_derived_from_the_stated_launch_hashrate() {
        assert_eq!(AGC_MIN_DIFFICULTY_MAINNET * 10, AGC_ASSUMED_LAUNCH_HASHRATE * AGC_TARGET_BLOCK_TIME, "D-21: floor = 0.1 x hashrate x target");
        // The literals, so mutating the floor and the target (or the hashrate) together cannot pass: 0.1 x 100 kH/s x 60 s (D-816).
        assert_eq!((AGC_MIN_DIFFICULTY_MAINNET, AGC_ASSUMED_LAUNCH_HASHRATE, AGC_TARGET_BLOCK_TIME), (600_000, 100_000, 60));
        for c in ConsensusConstants::mainnet() {
            assert_eq!(c.min_pow_difficulty(PowAlgorithm::RandomXM), Difficulty::from_u64(AGC_MIN_DIFFICULTY_MAINNET).unwrap());
            assert_ne!(c.min_pow_difficulty(PowAlgorithm::RandomXM), Difficulty::from_u64(12_000_000).unwrap(), "Tari's floor is gone (DW-30)");
        }
        for c in ConsensusConstants::testnet() {
            assert_eq!(c.min_pow_difficulty(PowAlgorithm::RandomXM), Difficulty::from_u64(60_000).unwrap());
        }
    }

    /// `docs/security/launch-security.md` A.3 item 4's sanity check, as a test (Story 1.25): on any network whose `H` is no longer the placeholder,
    /// `10 x min_difficulty <= H`. Today every `H` is `u64::MAX`, so this holds trivially, and it starts biting the day a real `H` ships.
    #[test]
    fn the_retirement_threshold_sits_far_above_the_difficulty_floor() {
        for (network, h) in [
            (Network::MainNet, AGC_CHECKPOINT_RETIREMENT_H_MAINNET),
            (Network::TestNet, AGC_CHECKPOINT_RETIREMENT_H_TESTNET),
            (Network::LocalNet, AGC_CHECKPOINT_RETIREMENT_H_LOCALNET),
        ] {
            for c in ConsensusConstants::for_network(network) {
                let floor = c.min_pow_difficulty(PowAlgorithm::RandomXM).as_u64();
                assert!(floor.saturating_mul(10) <= h, "{network}: 10 x floor {floor} > H {h} (launch-security.md A.3 item 4)");
            }
        }
    }

    /// The LWMA window is 90 blocks on every entry of every network (Story 1.25: 90 minutes at 60 s; it was 45 blocks at 120 s, the window
    /// Story 1.8 measured AGC's block timing under, `docs/design.md` §2.5, D-21). Pinned as a literal, not against the constant under test.
    #[test]
    fn the_difficulty_window_is_the_story_1_8_measured_value() {
        for network in ALL_NETWORKS {
            for (index, constants) in ConsensusConstants::for_network(network).iter().enumerate() {
                assert_eq!(
                    constants.difficulty_block_window(),
                    90,
                    "{network} entry {index}: LWMA window drifted from 90 blocks"
                );
            }
        }
    }

    /// The same-algorithm PoW backoff (TIP-RFC-MT-0004) is disabled on every AGC network: `pow_backoff_cap == 1`, so
    /// a run of consecutive RandomX blocks is never penalised.
    #[test]
    fn pow_backoff_is_disabled_on_every_network() {
        for network in ALL_NETWORKS {
            for constants in ConsensusConstants::for_network(network) {
                assert_eq!(
                    constants.pow_backoff_cap(),
                    POW_BACKOFF_DISABLED,
                    "{network}: backoff cap is not disabled"
                );
            }
        }
    }

    /// With the derived coinbase hasher on from genesis, the deep reorg anchor's activation height is 0, which makes
    /// the anchor inert at genesis: there is no legacy coinbase wire-format era to protect.
    #[test]
    fn the_deep_reorg_anchor_is_inert_at_genesis() {
        for network in ALL_NETWORKS {
            let constants = ConsensusConstants::for_network(network);
            assert_eq!(
                ConsensusConstants::derived_monero_coinbase_activation_height(&constants),
                0,
                "{network}: the derived coinbase rule is not active from genesis"
            );
        }
    }

    /// A `consensus_constants.json` written by a pre-fork binary is missing the three RandomXM advisory flags and
    /// `pow_backoff_cap`; `#[serde(default)]` must still let it parse, reading back as the pre-fork rules. This
    /// keeps the consensus-change alarm alive on upgrade even though AGC itself always runs with the rules on.
    #[test]
    fn the_previous_releases_json_shape_still_deserializes_with_pre_fork_defaults() {
        const FIELDS_ABSENT_FROM_THE_LAST_RELEASE: [&str; 6] = [
            "pow_variant",
            "randomx_v2_first_major_version",
            "aux_chain_merkle_proof_depth_binding",
            "strict_merkle_tree_parameter_decoding",
            "derive_monero_coinbase_hasher",
            "pow_backoff_cap",
        ];

        for network in ALL_NETWORKS {
            let current = ConsensusConstants::for_network(network);
            let mut json: serde_json::Value = serde_json::to_value(&current).expect("serializes");
            for entry in json.as_array_mut().expect("a vector of constants") {
                let map = entry.as_object_mut().expect("constants are a JSON object");
                for field in FIELDS_ABSENT_FROM_THE_LAST_RELEASE {
                    assert!(
                        map.remove(field).is_some(),
                        "{network}: {field} is not in the serialized shape; update this test"
                    );
                }
            }

            let previous: Vec<ConsensusConstants> =
                serde_json::from_value(json).unwrap_or_else(|e| panic!("{network}: previous release shape: {e}"));

            assert_eq!(previous.len(), current.len(), "{network}");
            for (index, constants) in previous.iter().enumerate() {
                assert!(
                    !constants.aux_chain_merkle_proof_depth_binding(),
                    "{network} entry {index}: must default to the pre-fork binding"
                );
                assert!(
                    !constants.strict_merkle_tree_parameter_decoding(),
                    "{network} entry {index}: must default to the pre-fork decoder"
                );
                assert!(
                    !constants.derive_monero_coinbase_hasher(),
                    "{network} entry {index}: must default to the pre-fork Monero coinbase wire format"
                );
                // A bare `#[serde(default)]` would give 0 here, which this field may never hold.
                assert_eq!(
                    constants.pow_backoff_cap(),
                    POW_BACKOFF_DISABLED,
                    "{network} entry {index}: must default to the backoff being disabled, never to 0"
                );
                // Story 19.2c: absent, the Monero version that names RandomX v2 reads back as no number.
                assert_eq!(
                    constants.randomx_v2_first_major_version(),
                    None,
                    "{network} entry {index}: must default to no number"
                );
                // Everything else must survive the round trip untouched, or the defaults are masking a real change.
                let mut expected = current.get(index).expect("same length").clone();
                expected.aux_chain_merkle_proof_depth_binding = false;
                expected.strict_merkle_tree_parameter_decoding = false;
                expected.derive_monero_coinbase_hasher = false;
                expected.pow_backoff_cap = POW_BACKOFF_DISABLED;
                assert_eq!(constants, &expected, "{network} entry {index}");
            }
        }
    }

    #[test]
    fn pow_variant_every_shipped_network_is_randomx_v1_from_height_zero() {
        for network in ALL_NETWORKS {
            let constants = ConsensusConstants::for_network(network);
            // Mainnet's vector has several entries (coinbase maturity tranches); the variant has exactly one value across
            // them, RandomX v1 from height 0, so no height on a shipped network dispatches anywhere else.
            assert_eq!(constants[0].effective_from_height, 0, "{network}");
            for (i, c) in constants.iter().enumerate() {
                assert_eq!(c.pow_variant(), PowVariant::RandomXv1, "{network} entry {i}");
            }
        }
    }

    #[test]
    fn pow_variant_is_selected_per_height_from_the_existing_vector() {
        let first = ConsensusConstantsBuilder::new(Network::LocalNet).build();
        let second = ConsensusConstantsBuilder::new(Network::LocalNet)
            .with_effective_from_height(100)
            .with_pow_variant(PowVariant::RandomXv2)
            .build();
        let v = vec![first, second];
        assert_eq!(runtime_lookup(&v, 99).pow_variant(), PowVariant::RandomXv1);
        assert_eq!(runtime_lookup(&v, 100).pow_variant(), PowVariant::RandomXv2);
        // Story 19.2c (D-905): the Monero version that names v2 is no longer a module constant; it is a field of the
        // same per-height entry, `None` unless an entry names it.
        assert_eq!(runtime_lookup(&v, 99).randomx_v2_first_major_version(), None);
        assert_eq!(runtime_lookup(&v, 100).randomx_v2_first_major_version(), None);
    }

    /// Story 19.2c (D-905 question 4). Wrong rule caught: a shipped placeholder (the old `17`, or any number) left in an
    /// entry, which would refuse a header for its Monero `major_version` on the day Monero raises it.
    #[test]
    fn story_19_2c_every_shipped_entry_names_no_version_for_v2() {
        for network in ALL_NETWORKS {
            for (i, c) in ConsensusConstants::for_network(network).iter().enumerate() {
                assert_eq!(c.randomx_v2_first_major_version(), None, "{network} entry {i}");
            }
        }
        for h in [0u64, 1, 1_000_000] {
            assert_eq!(
                ConsensusConstants::for_network_at_height(Network::MainNet, h).randomx_v2_first_major_version(),
                None,
                "MainNet at height {h}"
            );
        }
        assert_eq!(ConsensusConstantsBuilder::new(Network::MainNet).build().randomx_v2_first_major_version(), None);
    }

    /// Story 19.2c (D-905). Wrong rule caught: a number named by a later entry read at every height (or only from the
    /// entry at height 0), or a JSON from a previous release reading back as a number.
    #[test]
    fn story_19_2c_the_previous_releases_json_shape_reads_back_as_no_number() {
        let first = ConsensusConstantsBuilder::new(Network::LocalNet).build();
        let second = ConsensusConstantsBuilder::new(Network::LocalNet)
            .with_effective_from_height(100)
            .with_randomx_v2_first_major_version(Some(17))
            .build();
        let v = vec![first, second];
        assert_eq!(runtime_lookup(&v, 99).randomx_v2_first_major_version(), None);
        assert_eq!(runtime_lookup(&v, 100).randomx_v2_first_major_version(), Some(17));
        // Setting the number does not change the scheduled variant (no validation couples them).
        assert_eq!(runtime_lookup(&v, 100).pow_variant(), PowVariant::RandomXv1);

        for network in ALL_NETWORKS {
            let current = ConsensusConstants::for_network(network);
            let mut json: serde_json::Value = serde_json::to_value(&current).expect("serializes");
            for entry in json.as_array_mut().expect("a vector of constants") {
                let map = entry.as_object_mut().expect("constants are a JSON object");
                assert!(
                    map.remove("randomx_v2_first_major_version").is_some(),
                    "{network}: the field is not in the serialized shape"
                );
            }
            let previous: Vec<ConsensusConstants> =
                serde_json::from_value(json).unwrap_or_else(|e| panic!("{network}: previous release shape: {e}"));
            for (i, c) in previous.iter().enumerate() {
                assert_eq!(c.randomx_v2_first_major_version(), None, "{network} entry {i}");
            }
            // A JSON that names a number reads it back (the field round-trips; it is not ignored).
            let named = vec![ConsensusConstantsBuilder::new(network)
                .with_randomx_v2_first_major_version(Some(17))
                .build()];
            let back: Vec<ConsensusConstants> =
                serde_json::from_value(serde_json::to_value(&named).expect("serializes")).expect("parses");
            assert_eq!(back[0].randomx_v2_first_major_version(), Some(17), "{network}");
        }
    }

    #[test]
    fn the_builder_hands_out_the_rules_that_are_live_today() {
        for network in ALL_NETWORKS {
            let built = ConsensusConstantsBuilder::new(network).build();
            let constants = ConsensusConstants::for_network(network);
            let newest_scheduled = constants
                .iter()
                .map(|c| c.effective_from_height)
                .filter(|height| *height != UNSCHEDULED_ACTIVATION_HEIGHT)
                .max()
                .unwrap_or(0);
            let mut live = runtime_lookup(&constants, newest_scheduled).clone();
            // The builder's output is used as a single entry vector, so it is normalised to height 0
            live.effective_from_height = 0;
            assert_eq!(built, live, "{network} builder drifted from the live rules");
            // A single entry vector with a non-zero effective height breaks lookups that filter on it, such as the
            // coinbase maturity tranches.
            assert_eq!(built.effective_from_height(), 0, "{network}");
        }
    }

    /// Story 2.6u: there is no note-model flag. AGC's note model is the only model (the flag was TRUE on every network from
    /// Stories 2.6h and 2.6l), so the serialized constants of every network carry no `agc_note_model` key, and every
    /// other rule is exactly what shipped.
    #[test]
    fn there_is_no_agc_note_model_flag_in_the_constants_of_any_network() {
        for network in ALL_NETWORKS {
            let json = serde_json::to_value(ConsensusConstants::for_network(network)).expect("serializes");
            for entry in json.as_array().expect("a vector") {
                assert!(entry.get("agc_note_model").is_none(), "{network}: the flag is gone from the serialized shape");
            }
        }
    }

    /// Story 8.7a (D-89 §2): `AGC_BLOCKS_PER_EPOCH` is one number per network, and ⛔ mainnet's is 43,200 (Story 1.25; 21,600 at 120 s) and IS
    /// `phase1_math::BLOCKS_PER_EPOCH`. This is the vk-refusal shape: changing either side fails this test by name.
    #[test]
    fn agc_blocks_per_epoch_mainnet_is_43200_and_is_the_models_constant() {
        assert_eq!(ConsensusConstants::agc_blocks_per_epoch(Network::MainNet), 43_200);
        assert_eq!(agc_constants::AGC_BLOCKS_PER_EPOCH_MAINNET, phase1_math::BLOCKS_PER_EPOCH);
        assert_eq!(ConsensusConstants::agc_blocks_per_epoch(Network::MainNet), phase1_math::BLOCKS_PER_EPOCH);
        assert_eq!(ConsensusConstants::agc_blocks_per_epoch(Network::TestNet), 1_440);
        assert_eq!(ConsensusConstants::agc_blocks_per_epoch(Network::LocalNet), 10);
        for network in ALL_NETWORKS {
            assert!(ConsensusConstants::agc_blocks_per_epoch(network) > 0, "{network}: an epoch of 0 blocks divides by zero");
        }
    }

    /// Story 2.6a (D-41 item 6, second amendment): `AGC_COINBASE_MATURITY` is one number per network (1,440, 6, 2 since Story 1.25; 720 on mainnet
    /// at 120 s), for the chain's life; the legacy `coinbase_min_maturity` and its mainnet ramp are untouched (D-117: Story 2.6u keeps every value,
    /// pinned; AGC's note model never reads it).
    #[test]
    fn agc_coinbase_maturity_is_one_number_per_network_and_the_legacy_ramp_is_untouched() {
        assert_eq!(ConsensusConstants::agc_coinbase_maturity(Network::MainNet), 1_440);
        assert_eq!(ConsensusConstants::agc_coinbase_maturity(Network::TestNet), 6);
        assert_eq!(ConsensusConstants::agc_coinbase_maturity(Network::LocalNet), 2);
        // The function takes no height, and a network's answer is at least the longest value the legacy ramp ever held (Story 1.25: mainnet's
        // 1,440 keeps a day at 60 s and is above the ramp's 720): the decreasing ramp (720, 540, 360, 180) is the thing that must never apply to AGC's queue.
        for network in ALL_NETWORKS {
            let legacy: Vec<u64> = ConsensusConstants::for_network(network)
                .iter()
                .map(|c| c.coinbase_min_maturity())
                .collect();
            let longest = *legacy.iter().max().expect("at least one entry");
            // Exact, never `>=`: testnet and localnet hold exactly the legacy value; mainnet's one number is 1,440, twice the ramp's longest (720), pinned above.
            let want = if network == Network::MainNet { 1_440 } else { longest };
            assert_eq!(ConsensusConstants::agc_coinbase_maturity(network), want, "{network}: one number, held for life");
            assert!(ConsensusConstants::agc_coinbase_maturity(network) > 0, "{network}: a maturity of 0 is not a maturity");
        }
        // The legacy path is byte-identical: mainnet still ramps down, testnet and localnet still hold one value.
        let mainnet: Vec<u64> =
            ConsensusConstants::mainnet().iter().map(|c| c.coinbase_min_maturity()).collect();
        assert_eq!(mainnet, vec![720, 540, 360, 180]);
        assert_eq!(ConsensusConstants::testnet().iter().map(|c| c.coinbase_min_maturity()).collect::<Vec<_>>(), vec![6]);
        assert_eq!(ConsensusConstants::localnet().iter().map(|c| c.coinbase_min_maturity()).collect::<Vec<_>>(), vec![2]);
        // It is not a field: the serialized constants carry no such key, so nothing can override it per entry.
        let json = serde_json::to_value(ConsensusConstants::mainnet()).expect("serializes");
        for entry in json.as_array().expect("a vector") {
            assert!(entry.get("agc_coinbase_maturity").is_none());
        }
    }

    /// Story 2.6u: a `consensus_constants.json` written while the flag existed (it carries `"agc_note_model": true`) must still
    /// read, and read as exactly the current constants: the key is ignored, never an error and never a rule.
    #[test]
    fn a_json_carrying_the_removed_agc_note_model_field_still_deserializes() {
        for network in ALL_NETWORKS {
            let current = ConsensusConstants::for_network(network);
            let mut json: serde_json::Value = serde_json::to_value(&current).expect("serializes");
            for entry in json.as_array_mut().expect("a vector of constants") {
                let map = entry.as_object_mut().expect("constants are a JSON object");
                assert!(map.insert("agc_note_model".to_string(), serde_json::Value::Bool(true)).is_none());
            }
            let older: Vec<ConsensusConstants> = serde_json::from_value(json).expect("the older shape still reads");
            assert_eq!(older, current, "{network}: a stale flag key must change nothing");
        }
    }
}


#[cfg(test)]
mod test {
    #![allow(clippy::indexing_slicing)]

    use crate::{
        consensus::{
            ConsensusConstants,
            emission::{Emission, EmissionSchedule},
        },
        tari_amount::MicroMinotari,
        transaction_components::{OutputType, RangeProofType},
    };

    #[test]
    fn hybrid_pow_constants_are_well_formed() {
        ConsensusConstants::localnet();
        ConsensusConstants::testnet();
        ConsensusConstants::mainnet();
    }

    /// **DW-22.** This pinned Tari's own inflating tail (`inflation_bips` of *current supply*
    /// recomputed every `tail_epoch_length` blocks), configured per network via
    /// `with_emission_amounts`. Story 2.3 replaces the whole schedule with D-10/D-11's rule --
    /// fixed `MONEY_SUPPLY`, shift and 600 AGC floor, with **no per-network parameters left to
    /// configure** (`docs/design.md` §9: frozen at genesis, identical on every network). This
    /// checks that directly: every network shares the one schedule, block 1 pays exactly what
    /// `reference/phase1-math` proves (`docs/economy.md` §3), and the schedule crosses from the
    /// decaying curve to the flat 600 AGC tail exactly where an independent block-by-block replay
    /// found it (`reference/phase1-math`'s own
    /// `the_main_curve_ends_and_the_tail_begins_exactly_where_computed` pins the same transition).
    #[test]
    fn the_emission_schedule_follows_the_60_s_factor_22_curve_and_the_300_agc_tail() {
        // Constructing every network's constants must not panic -- and none of them carries an
        // emission parameter any more; there is nothing left here for a network to configure.
        ConsensusConstants::localnet();
        ConsensusConstants::testnet();
        ConsensusConstants::mainnet();

        let schedule = EmissionSchedule::new();

        // No genesis block coinbase (FR3).
        assert_eq!(schedule.block_reward(0), MicroMinotari(0));
        // Coinbases start at block 1, at exactly the reward reference/phase1-math proves.
        let first_reward = schedule.block_reward(1);
        assert_eq!(first_reward, MicroMinotari(4_398_046_511_103)); // Story 1.25: (2^64 - 1) >> 22 (8,796 AGC at 120 s)
        assert_eq!(schedule.supply_at_block(1), first_reward);

        // The last block still on the decaying curve, and the first on the flat tail.
        // Story 1.25: heights 11,262,264 / 11,262,265 at 60 s (5,631,132 / 5,631,133 at 120 s), by an independent replay.
        let last_main_curve_reward = schedule.block_reward(11_262_264);
        let first_tail_reward = schedule.block_reward(11_262_265);
        assert_eq!(last_main_curve_reward, MicroMinotari(300_000_062_968));
        assert_eq!(first_tail_reward, MicroMinotari(300_000_000_000));
        assert!(last_main_curve_reward > first_tail_reward, "the last curve block must still exceed the floor");

        // And the tail stays exactly flat, arbitrarily far past that -- never a percentage that
        // would drift with supply (D-12).
        assert_eq!(schedule.block_reward(11_262_265 + 1_000_000), MicroMinotari(300_000_000_000));
    }

    #[test]
    fn range_proof_types_coverage() {
        let output_type_variants = OutputType::all();
        let range_proof_type_variants = RangeProofType::all();

        let permitted_range_proof_types = ConsensusConstants::current_permitted_range_proof_types().to_vec();
        for item in &output_type_variants {
            let entries = permitted_range_proof_types
                .iter()
                .filter(|&x| x.0 == *item)
                .collect::<Vec<_>>();
            assert_eq!(entries.len(), 1);
            assert!(!entries[0].1.is_empty());
        }

        let permitted_range_proof_types = ConsensusConstants::all_range_proof_types().to_vec();
        for output_type in output_type_variants {
            let entries = permitted_range_proof_types
                .iter()
                .filter(|&x| x.0 == output_type)
                .collect::<Vec<_>>();
            assert_eq!(entries.len(), 1);
            for range_proof_type in &range_proof_type_variants {
                assert!(entries[0].1.contains(range_proof_type));
            }
        }
    }
}

/// Story 2.1, FR3: genesis allocates nothing on any AGC network, mainnet included -- unlike the Tari networks this was
/// forked from (see `docs/design.md` §2.4).
#[cfg(test)]
mod agc_test {
    use tari_common::configuration::Network;

    use super::*;

    const ALL_AGC_NETWORKS: [Network; 3] = [Network::MainNet, Network::TestNet, Network::LocalNet];

    #[test]
    fn every_agc_network_produces_constants_without_panicking() {
        for network in ALL_AGC_NETWORKS {
            let constants = ConsensusConstants::for_network(network);
            assert!(!constants.is_empty(), "{network} produced no consensus constants");
        }
    }

    #[test]
    fn no_agc_network_carries_a_pre_mine_value() {
        for network in ALL_AGC_NETWORKS {
            for constants in ConsensusConstants::for_network(network) {
                assert_eq!(
                    constants.pre_mine_value(),
                    MicroMinotari(0),
                    "{network} has a non-zero pre_mine_value, which violates FR3 (no premine, no founder reward)"
                );
            }
        }
    }
}

// Story 19.13b (D-834, AGC-07): the test-only LocalNet profile whose difficulty is free to move. The tests of the constants and the switch; the gate, the genesis and the LWMA tests are in
// `tari_core` (`chain_storage/free_difficulty.rs`, `blocks/agc_block/genesis_manifest_tests.rs`, `chain_storage/agc_state/tests/story_19_13b.rs`).
#[cfg(test)]
mod story_19_13b_tests {
    use super::*;

    fn bounds(entry: &ConsensusConstants) -> (Difficulty, Difficulty) {
        (entry.min_pow_difficulty(PowAlgorithm::RandomXM), entry.max_pow_difficulty(PowAlgorithm::RandomXM))
    }

    /// Would catch: a default build that lets the switch's value change LocalNet (the shipped constants moving with a variable it must never read), or that moves
    /// MainNet or TestNet. Runs in BOTH builds: with the feature on only the `None` rows are compared (the `Some("1")` row is the profile, test 2).
    #[test]
    fn story_19_13b_the_default_localnet_constants_are_unchanged_whatever_the_value_offered() {
        let off = ConsensusConstants::localnet_with_switch(None);
        assert_eq!(off.len(), 1, "one entry");
        assert_eq!(bounds(&off[0]), (Difficulty::min(), Difficulty::min()), "LocalNet is min = max = 1 without the switch");
        assert_eq!(off[0].pow_target_block_interval(PowAlgorithm::RandomXM), AGC_TARGET_BLOCK_TIME);
        #[cfg(not(feature = "localnet-free-difficulty"))]
        {
            for offered in [Some("1"), Some("0"), Some("true"), Some(""), Some("garbage")] {
                assert_eq!(ConsensusConstants::localnet_with_switch(offered), off, "a default build ignores {offered:?}");
            }
            // `localnet()` of a process with no variable (a default build never reads it) is the same schedule, every field.
            assert_eq!(ConsensusConstants::localnet(), off);
        }
        #[cfg(feature = "localnet-free-difficulty")]
        if std::env::var(ConsensusConstants::free_difficulty_env()).is_err() {
            assert_eq!(ConsensusConstants::localnet().len(), off.len());
            assert_eq!(ConsensusConstants::localnet()[0], off[0]);
        }
        // The shipped networks do not read the switch at all.
        let testnet = ConsensusConstants::testnet();
        assert_eq!(bounds(&testnet[0]), (Difficulty::from_u64(60_000).unwrap(), Difficulty::max()));
        let mainnet = ConsensusConstants::mainnet();
        assert_eq!(bounds(&mainnet[0]), (Difficulty::from_u64(AGC_MIN_DIFFICULTY_MAINNET).unwrap(), Difficulty::max()));
    }

    /// Would catch: a profile that frees more than the two bounds (a changed target time, window, future-time limit or flag), or whose maximum is not `Difficulty::max()`.
    #[cfg(feature = "localnet-free-difficulty")]
    #[test]
    fn story_19_13b_the_profile_frees_the_minimum_and_the_maximum_and_nothing_else() {
        let default = ConsensusConstants::localnet_with_switch(None);
        let profile = ConsensusConstants::localnet_free_difficulty();
        assert_eq!(profile.len(), 1);
        assert_eq!(bounds(&profile[0]), (Difficulty::min(), Difficulty::max()));
        assert_ne!(profile[0], default[0], "the profile differs from the default");
        // Put the two bounds back and every field of the entry is the default's.
        let mut restored = profile[0].clone();
        restored.proof_of_work = default[0].proof_of_work.clone();
        assert_eq!(restored, default[0], "nothing but the RandomXM bounds moved");
        assert_eq!(profile[0].current_permitted_pow_algos(), default[0].current_permitted_pow_algos());
        assert_eq!(profile[0].pow_target_block_interval(PowAlgorithm::RandomXM), 60);
        assert_eq!(profile[0].difficulty_block_window(), 90);
        assert_eq!(profile[0].future_time_limit_seconds(), 540);
        assert_eq!(profile[0].pow_backoff_cap(), POW_BACKOFF_DISABLED);
        // The switch reads through `localnet_with_switch`: on gives the profile, off the default.
        assert_eq!(ConsensusConstants::localnet_with_switch(Some("1")), profile);
        assert_eq!(ConsensusConstants::localnet_with_switch(None), default);
        // MainNet and TestNet never see it.
        assert_eq!(bounds(&ConsensusConstants::testnet()[0]).1, Difficulty::max());
        assert_eq!(bounds(&ConsensusConstants::testnet()[0]).0, Difficulty::from_u64(60_000).unwrap());
    }

    /// Would catch: a switch that accepts `true`, `0`, an empty string, a padded `1` or any number but 1 (a typo turning the profile on, or silently off), or an error that does not
    /// name the variable.
    #[cfg(feature = "localnet-free-difficulty")]
    #[test]
    fn story_19_13b_the_switch_reads_one_exactly_and_refuses_anything_else() {
        assert_eq!(ConsensusConstants::parse_free_difficulty(None), Ok(false));
        assert_eq!(ConsensusConstants::parse_free_difficulty(Some("1")), Ok(true));
        for bad in ["0", "", "true", "1 ", "01", "2", " 1", "yes", "TRUE"] {
            let e = ConsensusConstants::parse_free_difficulty(Some(bad)).expect_err(bad);
            assert!(e.contains("AGC_LOCALNET_FREE_DIFFICULTY"), "{bad:?}: {e}");
        }
        assert_eq!(ConsensusConstants::free_difficulty_env(), "AGC_LOCALNET_FREE_DIFFICULTY");
        // An invalid value does not turn the profile on in the constants (the start gate refuses it).
        assert_eq!(ConsensusConstants::localnet_with_switch(Some("true")), ConsensusConstants::localnet_with_switch(None));
    }

    /// Would catch: `localnet()` that never reads the variable (or passes `None`), so the profile can never arm in a running node while every test of the switch through
    /// `localnet_with_switch` stays green; a variable that arms the profile on MainNet or TestNet; a value other than `1` arming it. The process environment is shared: this suite
    /// runs with `--test-threads=1` (the recipe) and the guard restores the variable on every exit.
    #[cfg(feature = "localnet-free-difficulty")]
    #[test]
    fn story_19_13b_localnet_reads_the_variable_and_only_localnet_does() {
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
        let default = ConsensusConstants::localnet();
        assert_eq!(bounds(&default[0]), (Difficulty::min(), Difficulty::min()), "variable unset: the default LocalNet");
        unsafe { std::env::set_var(VAR, "1") };
        let on = ConsensusConstants::localnet();
        assert_eq!(bounds(&on[0]), (Difficulty::min(), Difficulty::max()), "variable 1: the profile");
        assert_eq!(on, ConsensusConstants::localnet_free_difficulty(), "localnet() reads the variable into exactly the profile");
        for bad in ["0", "", "true", "1 ", "2"] {
            unsafe { std::env::set_var(VAR, bad) };
            assert_eq!(ConsensusConstants::localnet(), default, "{bad:?} does not arm the profile in the constants (the start gate refuses it)");
        }
        unsafe { std::env::set_var(VAR, "1") };
        assert_eq!(bounds(&ConsensusConstants::testnet()[0]).0, Difficulty::from_u64(60_000).unwrap(), "TestNet ignores the variable");
        assert_eq!(bounds(&ConsensusConstants::mainnet()[0]).0, Difficulty::from_u64(AGC_MIN_DIFFICULTY_MAINNET).unwrap(), "MainNet ignores the variable");
    }

    /// Would catch: the profile applied AFTER the seventh-list branch (the second entry default) or only to the first entry; the seventh list's version range or height moved by the profile.
    #[cfg(all(feature = "localnet-free-difficulty", feature = "test-list7"))]
    #[test]
    fn story_19_13b_the_profile_and_the_seventh_list_compose_in_either_order_of_reading() {
        const H: u64 = 5;
        let with = ConsensusConstants::with_test_list7_at(ConsensusConstants::localnet_with_switch(Some("1")), H);
        assert_eq!(with.len(), 2);
        for entry in &with {
            assert_eq!(bounds(entry), (Difficulty::min(), Difficulty::max()), "both entries carry the freed bounds");
        }
        assert_eq!(with[1].effective_from_height(), H);
        assert_eq!(with[1].valid_blockchain_version_range(), &(1..=1));
        assert_eq!(with[0].valid_blockchain_version_range(), &(0..=0));
        // Without the profile the second entry has the default bounds.
        let without = ConsensusConstants::with_test_list7_at(ConsensusConstants::localnet_with_switch(None), H);
        assert_eq!(without.len(), 2);
        for entry in &without {
            assert_eq!(bounds(entry), (Difficulty::min(), Difficulty::min()));
        }
        // The list-7 schedule alone is the profile schedule with the bounds put back.
        let mut back = with.clone();
        for e in &mut back {
            e.proof_of_work = without[0].proof_of_work.clone();
        }
        assert_eq!(back, without);
        // Applying the profile after the branch (the wrong order) would give the same two entries here, so the order is pinned by `localnet()`'s source: the switch is read first.
        let src = include_str!("consensus_constants.rs");
        let body = &src[src.find("    pub fn localnet() -> Vec<Self> {").expect("localnet()")..];
        let switch_at = body.find("localnet_with_switch(").expect("the switch is read in localnet()");
        let list7_at = body.find("with_test_list7_at(consensus_constants, height)").expect("the seventh-list branch");
        assert!(switch_at < list7_at, "the free-difficulty switch is applied BEFORE the seventh-list branch");
    }
}
