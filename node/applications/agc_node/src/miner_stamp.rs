// Copyright 2026. The AggoraCoin Project
//
// Story 19.17a (D-834, D-914; AGC-07): **the stamp a miner writes into a block's header, and what the miner says it sees.** The LWMA reads the
// stamps, not the clock, so the ten-node difficulty legs (Story 19.17b) steer the target by the stamps their blocks carry: `agc_miner --stamp MODE`.
//
//   template          the template's own stamp, `max(now, the lowest stamp allowed)` (the node's `template_header`): the block is the template's, untouched
//   median-plus-one   the median of the parents' stamps plus 1, the lowest stamp the node accepts unless one of those parents is stamped
//                     more than the future-time limit and one second above the median (at exactly that, median + 1 is still legal)
//   limit[:M]         `now + future_time_limit - M` (M defaults to 5 s), inside the highest stamp the node accepts on a clock a few ms apart
//   spacing:S         the last parent's stamp plus S seconds: a chain stamped S seconds a block whatever the real time
//
// The MINER makes only legal blocks: a mode whose stamp would be at or under the median, too far below the highest parent or over the limit is REFUSED by name, never clamped (an
// illegal stamp is the forge's, `examples/agc_pow_forge.rs`). The rules are the node's, read never typed: the parents taken are the node's
// (`min(median_count, height)` of them, the genesis included), their median is taken as `calc_median_timestamp` takes it (an even count: the floor
// of the mean of the two middle stamps, in `u128`), and the future-time limit and the median count are the miner's own `rules` for the height.
//
// The stamp is in the mining hash, so a changed stamp needs a new merge-mining hash: the miner asks `agc_node::merge_mining_hash_of` for the edited
// block's (the template's own hash is for the template's stamp). Nothing a node accepts depends on this file. `[CANDIDATE]`; nothing clears I-9.
//
// This file names no AGC block type (the reachability guard, D-852): the parents arrive as 155 B stripped headers (`GetAgcHeaderRange`), decoded by
// `PrunedHeader::decode`, and the genesis (never served) is the stamp this build derives for its network.
use std::str::FromStr;

use borsh::BorshDeserialize;
use minotari_app_grpc::tari_rpc::{self, base_node_client::BaseNodeClient};
use serde_json::{Value, json};
use tari_common::configuration::Network;
use tari_core::blocks::{
    agc_block::pruned::{PRUNED_HEADER_BYTES, PrunedBlock, PrunedHeader, prune_block_bytes},
    genesis_block::agc_genesis_timestamp,
};
use tari_transaction_components::tari_proof_of_work::ProofOfWork;
use tonic::transport::Channel;

/// `limit` with no margin given: 5 s inside the limit.
pub const DEFAULT_LIMIT_MARGIN_S: u64 = 5;

/// How the miner stamps a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StampMode {
    /// The template's stamp: the block is the template's, as before this option existed.
    #[default]
    Template,
    /// The median of the parents' stamps plus 1.
    MedianPlusOne,
    /// `now + future_time_limit - margin_s`.
    Limit { margin_s: u64 },
    /// The last parent's stamp plus `secs`.
    Spacing { secs: u64 },
}

impl StampMode {
    /// The mode as the option writes it (`limit` always with its margin).
    pub fn name(&self) -> String {
        match self {
            StampMode::Template => "template".into(),
            StampMode::MedianPlusOne => "median-plus-one".into(),
            StampMode::Limit { margin_s } => format!("limit:{margin_s}"),
            StampMode::Spacing { secs } => format!("spacing:{secs}"),
        }
    }

    /// Whether the mode edits the template's block (every mode but `template`).
    pub fn edits_the_block(&self) -> bool {
        *self != StampMode::Template
    }
}

impl FromStr for StampMode {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let seconds = |what: &str, text: &str| -> Result<u64, String> {
            if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
                return Err(format!("--stamp {s:?}: {what} must be a whole number of seconds, not {text:?}"));
            }
            text.parse::<u64>().map_err(|e| format!("--stamp {s:?}: {what}: {e}"))
        };
        match s {
            "template" => Ok(StampMode::Template),
            "median-plus-one" => Ok(StampMode::MedianPlusOne),
            "limit" => Ok(StampMode::Limit { margin_s: DEFAULT_LIMIT_MARGIN_S }),
            _ => {
                if let Some(m) = s.strip_prefix("limit:") {
                    Ok(StampMode::Limit { margin_s: seconds("the margin M of limit:M", m)? })
                } else if let Some(t) = s.strip_prefix("spacing:") {
                    Ok(StampMode::Spacing { secs: seconds("the spacing S of spacing:S", t)? })
                } else {
                    Err(format!("--stamp {s:?} is not a mode: template, median-plus-one, limit, limit:M or spacing:S (M and S in seconds)"))
                }
            },
        }
    }
}

/// The heights of the parents the node compares a block at `height` with: the last `min(median_count, height)` below it, the genesis counted.
pub fn parent_heights(height: u64, median_count: usize) -> std::ops::Range<u64> {
    let count = (median_count as u64).min(height);
    (height - count)..height
}

/// **The median the node takes** of `stamps` (`calc_median_timestamp`): sorted; an odd count, the middle one; an even count, the floor of the mean
/// of the two middle ones, computed in `u128`. None for no stamps.
pub fn median_stamp(stamps: &[u64]) -> Option<u64> {
    let mut s = stamps.to_vec();
    s.sort_unstable();
    let mid = s.len() / 2;
    match s.len() {
        0 => None,
        n if n % 2 == 1 => Some(s[mid]),
        _ => Some(u64::try_from((u128::from(s[mid - 1]) + u128::from(s[mid])) / 2).unwrap_or(u64::MAX)),
    }
}

/// **The stamp `mode` gives a block** whose parents' stamps are `parent_stamps` (oldest first, newest last; the last `median_count` are the ones the
/// median is over), at clock `now`, under the future-time limit `future_time_limit`, for a template stamped `template_stamp`.
/// `Template` gives `template_stamp` and looks at nothing else. Every other mode gives its stamp only when the node would accept it: above the median,
/// at most `future_time_limit` below the highest stamp of the window (the rule uses that one limit both ways) and at most `now + future_time_limit`; otherwise an error naming the mode and the numbers, never a clamped stamp.
pub fn stamp_for(
    mode: StampMode,
    parent_stamps: &[u64],
    now: u64,
    future_time_limit: u64,
    median_count: usize,
    template_stamp: u64,
) -> Result<u64, String> {
    if mode == StampMode::Template {
        return Ok(template_stamp);
    }
    let name = mode.name();
    let window = &parent_stamps[parent_stamps.len().saturating_sub(median_count.max(1))..];
    let median = median_stamp(window).ok_or_else(|| format!("--stamp {name}: no parent stamp to take a median of"))?;
    let limit = now.checked_add(future_time_limit).ok_or_else(|| format!("--stamp {name}: the clock plus the future-time limit overflows"))?;
    let stamp = match mode {
        StampMode::Template => unreachable!("returned above"),
        StampMode::MedianPlusOne => median.checked_add(1).ok_or_else(|| format!("--stamp {name}: the median is the largest stamp"))?,
        StampMode::Limit { margin_s } => limit.checked_sub(margin_s).ok_or_else(|| {
            format!("--stamp {name}: the margin {margin_s} s is more than the clock plus the future-time limit ({limit})")
        })?,
        StampMode::Spacing { secs } => {
            let last = *window.last().expect("a median was taken, so there is a stamp");
            last.checked_add(secs).ok_or_else(|| format!("--stamp {name}: the last stamp plus {secs} s overflows"))?
        },
    };
    if stamp <= median {
        return Err(format!(
            "--stamp {name} gives {stamp}, at or under the median {median} of the last {} parent stamp(s): the node would refuse it, so the miner does not mine it",
            window.len()
        ));
    }
    let lowest = window.iter().max().expect("a median was taken, so there is a stamp").saturating_sub(future_time_limit);
    if stamp < lowest {
        return Err(format!(
            "--stamp {name} gives {stamp}, more than {future_time_limit} s below the highest of the last {} parent stamp(s) (the lowest allowed is {lowest}): the node would refuse it, so the miner does not mine it",
            window.len()
        ));
    }
    if stamp > limit {
        return Err(format!(
            "--stamp {name} gives {stamp}, over the limit {limit} (the clock {now} plus the future-time limit {future_time_limit} s): the node would refuse it, so the miner does not mine it"
        ));
    }
    Ok(stamp)
}

/// The clock, in seconds since the epoch.
pub fn now_secs() -> Result<u64, String> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .map_err(|e| format!("the clock is before 1970: {e}"))
}

/// The words a refusal of `stamps_of_headers` carries when the parents end at a block other than the template's parent: the tip moved between the
/// template and the header read, an ordinary race on a network with more than one miner. `agc_miner` asks for a new template on it.
pub const TIP_MOVED: &str = "the tip moved; ask again";

/// The stamps of the parents of the block at `height` whose parent is `prev_hash`, from the stripped headers `headers` the node served for
/// `parent_heights(height, median_count)` (from height 1: the genesis is never served) and this build's genesis stamp `genesis_stamp` (used when
/// the genesis is a parent). The headers must run on without a gap and the last must be the block `prev_hash` names, so the stamps are the chain the
/// template extends and not a chain the tip moved to between two reads.
pub fn stamps_of_headers(
    network: Network,
    height: u64,
    prev_hash: &[u8],
    median_count: usize,
    genesis_stamp: u64,
    headers: &[Vec<u8>],
) -> Result<Vec<u64>, String> {
    let range = parent_heights(height, median_count);
    let mut stamps = Vec::with_capacity(range.clone().count());
    let mut want = range.start;
    if want == 0 && !range.is_empty() {
        stamps.push(genesis_stamp);
        want = 1;
    }
    let mut last_hash: Option<Vec<u8>> = None;
    for raw in headers {
        let (h, rest) = PrunedHeader::decode(raw).map_err(|e| format!("a parent header does not decode: {e}"))?;
        if !rest.is_empty() {
            return Err(format!("a parent header has {} byte(s) after it", rest.len()));
        }
        if h.height != want {
            return Err(format!("the node served the header of height {} where {want} was wanted", h.height));
        }
        if let Some(prev) = &last_hash {
            if h.prev_hash.as_slice() != prev.as_slice() {
                return Err(format!("the header of height {} does not link to the one below it", h.height));
            }
        }
        last_hash = Some(h.hash_for_network(network).to_vec());
        stamps.push(h.timestamp.as_u64());
        want += 1;
    }
    if want != range.end {
        return Err(format!("the node served the parents up to height {} of the {} wanted (to {})", want.saturating_sub(1), range.clone().count(), range.end - 1));
    }
    if let Some(last) = last_hash {
        if last.as_slice() != prev_hash {
            return Err(format!("the parent at height {} is not the block the template extends: {TIP_MOVED}", height - 1));
        }
    }
    Ok(stamps)
}

/// **The parents' stamps of the block at `height`**, read from the node (`GetAgcHeaderRange`, one call: the median count is far under its range cap).
pub async fn read_parent_stamps(
    node: &mut BaseNodeClient<Channel>,
    network: Network,
    height: u64,
    prev_hash: &[u8],
    median_count: usize,
) -> Result<Vec<u64>, String> {
    if height == 0 {
        return Err("the genesis has no parent".into());
    }
    let range = parent_heights(height, median_count);
    let start = range.start.max(1);
    let headers = if start < range.end {
        node.get_agc_header_range(tari_rpc::AgcHeaderRangeRequest { start_height: start, end_height: range.end })
            .await
            .map_err(|e| format!("parent headers {start}..{}: {} ({})", range.end, e.message(), e.code()))?
            .into_inner()
            .headers
    } else {
        Vec::new()
    };
    stamps_of_headers(network, height, prev_hash, median_count, agc_genesis_timestamp(network), &headers)
}

/// **The miner's JSON line, with this story's fields added** to `line` (an object): the block's `stamp`, its `stamp_mode`, and `achieved`, the
/// difficulty the solver's hash reached (null on the no-hashing path). Additive: no field already in `line` changes.
pub fn with_stamp_fields(mut line: Value, stamp: u64, mode: StampMode, achieved: Option<u64>) -> Value {
    if let Some(o) = line.as_object_mut() {
        o.insert("stamp".into(), json!(stamp));
        o.insert("stamp_mode".into(), json!(mode.name()));
        o.insert("achieved".into(), json!(achieved));
    }
    line
}

/// **`agc_miner --probe`'s one line:** what the node's template says about the next block (`tip_hash` is the template's `prev_hash`, so a
/// sample names the chain it was read on), and the parents its stamp is judged against.
pub fn probe_line(
    height: u64,
    target_difficulty: u64,
    tip_hash: &[u8],
    template_stamp: u64,
    parent_stamps: &[u64],
    future_time_limit: u64,
    median_count: usize,
) -> Value {
    json!({"height": height, "target_difficulty": target_difficulty, "tip_hash": hex::encode(tip_hash), "template_stamp": template_stamp,
           "median_stamp": median_stamp(&parent_stamps[parent_stamps.len().saturating_sub(median_count.max(1))..]),
           "future_time_limit": future_time_limit, "median_count": median_count, "parent_stamps": parent_stamps})
}

/// **The sanity check before any restamp:** `computed`, this tool's merge-mining hash of the UNEDITED template, must be `template`, the hash the
/// node put in the template. If not, the tool and the node disagree on the NETWORK (the mining hash is the header's fields under a network's tag), and a
/// hash the tool computes for an edited header would be its own and not the node's: refused, never mined. It does NOT catch a profile mismatch: the
/// free-difficulty profile moves the genesis, not the mining-hash formula, so a default-build tool and a profile node agree here (a block on the wrong
/// genesis is the node's to refuse).
pub fn check_template_hash(computed: [u8; 32], template: &[u8]) -> Result<(), String> {
    if computed.as_slice() == template {
        Ok(())
    } else {
        Err(format!(
            "this tool's merge-mining hash of the node's template is {} but the node's is {}: the tool and the node disagree on the network \
             (a node started for another network?); refusing to mine",
            hex::encode(computed),
            hex::encode(template)
        ))
    }
}

/// **Writes `stamp` into a template block's header and returns the EDITED header's merge-mining hash** (`agc_node::merge_mining_hash_of`):
/// `agc_miner`'s per-block restamp, shared with the forge and the tests. A macro, not a function, so that this file names no AGC block type (the
/// reachability guard, D-852): it reads the proto block's `header` field where it is expanded. `Result<[u8; 32], String>`.
#[macro_export]
macro_rules! restamp_block {
    ($block:expr, $stamp:expr, $network:expr) => {{
        match $block.header.as_mut() {
            None => Err(String::from("the template has no header")),
            Some(header) => {
                header.timestamp = $stamp;
                $crate::merge_mining_hash_of(&$block, $network)
            },
        }
    }};
}

/// The bytes of the stripped header before its `pow_algo`: version, height, `prev_hash`, timestamp, `note_root`, `body_root` (the 1-byte algorithm,
/// the 32-byte digest of the proof and the 8-byte nonce follow).
pub const HEADER_HEAD_BYTES: usize = PRUNED_HEADER_BYTES - 1 - 32 - 8;

/// **The `pow_data` of a block, cut from its canonical bytes `block`, and checked against `stripped`, the node's own 155 B stripped header of that
/// height, EVERY byte of it, the 32-byte digest of the proof included:** the node's own pruning (`prune_block_bytes`, which decodes the header, checks
/// the body root and derives the stripped header with the proof's digest) must give exactly `stripped`. The proof is then cut from the same bytes in the
/// header's layout (the fields before it, `ProofOfWork`, the nonce after it), and the fields around the cut are checked to be the stripped header's.
pub fn pow_data_of_block_bytes(network: Network, block: &[u8], stripped: &[u8]) -> Result<Vec<u8>, String> {
    if stripped.len() != PRUNED_HEADER_BYTES {
        return Err(format!("the stripped header is {} bytes, not {PRUNED_HEADER_BYTES}", stripped.len()));
    }
    let record = prune_block_bytes(network, block).map_err(|e| format!("the node's pruning refuses the block's bytes: {e}"))?;
    let (derived, _) = PrunedBlock::decode_header(&record).map_err(|e| format!("the pruned record's header: {e}"))?;
    if derived.encode().as_slice() != stripped {
        return Err("the block's stripped header (its proof's digest included) is not the node's stripped header of that height: not that block".into());
    }
    let head = block.get(..HEADER_HEAD_BYTES).ok_or("the block is shorter than a header")?;
    let mut rest = &block[HEADER_HEAD_BYTES..];
    let pow = ProofOfWork::deserialize_reader(&mut rest).map_err(|e| format!("the block's proof of work does not decode: {e}"))?;
    let nonce = rest.get(..8).ok_or("the block ends inside its header's nonce")?;
    if head != &stripped[..HEADER_HEAD_BYTES] || block[HEADER_HEAD_BYTES] != stripped[HEADER_HEAD_BYTES] || nonce != &stripped[HEADER_HEAD_BYTES + 33..] {
        return Err("the cut does not line up with the stripped header's fields: the header layout is not the one this tool reads".into());
    }
    Ok(pow.pow_data.into_vec())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tari_core::{
        chain_storage::{agc_selector::ChainModelHost, chain_model_driver::ChainModelDriver},
        consensus::BaseNodeConsensusManager,
    };
    use tari_storage::lmdb_store::LMDBConfig;

    use super::*;
    use crate::{
        grpc::{
            agc_blocks::{ProtoCoinbase, submit, template},
            agc_header_range,
        },
        miner_pow::{MoneroTemplate, build_pow},
    };

    const NET: Network = Network::LocalNet;
    const FTL: u64 = 540;

    #[test]
    fn story_19_17_a_stamp_mode_is_parsed_exactly_and_anything_else_is_refused() {
        let ok = |s: &str| s.parse::<StampMode>().unwrap_or_else(|e| panic!("{s}: {e}"));
        assert_eq!(ok("template"), StampMode::Template);
        assert_eq!(StampMode::default(), StampMode::Template, "no --stamp is the template's stamp");
        assert_eq!(ok("median-plus-one"), StampMode::MedianPlusOne);
        assert_eq!(ok("limit"), StampMode::Limit { margin_s: DEFAULT_LIMIT_MARGIN_S });
        assert_eq!(ok("limit:0"), StampMode::Limit { margin_s: 0 });
        assert_eq!(ok("limit:30"), StampMode::Limit { margin_s: 30 });
        assert_eq!(ok("spacing:60"), StampMode::Spacing { secs: 60 });
        assert_eq!(ok("spacing:1"), StampMode::Spacing { secs: 1 });
        // the name round-trips
        for m in ["template", "median-plus-one", "limit:5", "spacing:60"] {
            assert_eq!(ok(m).name(), m);
        }
        for bad in ["", "Template", "median", "median+1", "limit:", "limit:-1", "limit:+5", "limit:5s", "limit:1.5", "spacing", "spacing:", "spacing:x", " spacing:60", "spacing:60 ", "spacing:99999999999999999999", "now"] {
            let e = bad.parse::<StampMode>().expect_err(bad);
            assert!(e.contains("--stamp"), "{bad:?}: {e}");
        }
    }

    #[test]
    fn story_19_17_median_plus_one_is_the_nodes_median_plus_one_for_odd_and_even_counts() {
        // odd: the middle one, whatever the order
        assert_eq!(median_stamp(&[30, 10, 20]), Some(20));
        assert_eq!(stamp_for(StampMode::MedianPlusOne, &[30, 10, 20], 1_000, FTL, 11, 999).unwrap(), 21);
        // even: the floor of the mean of the two middle ones
        assert_eq!(median_stamp(&[10, 20, 31, 40]), Some(25));
        assert_eq!(stamp_for(StampMode::MedianPlusOne, &[10, 20, 31, 40], 1_000, FTL, 11, 999).unwrap(), 26);
        // the mean is taken without overflow
        assert_eq!(median_stamp(&[u64::MAX, u64::MAX - 1]), Some(u64::MAX - 1));
        assert_eq!(median_stamp(&[]), None);
        // only the last `median_count` parents count
        let parents: Vec<u64> = (1..=20).map(|i| i * 100).collect();
        assert_eq!(stamp_for(StampMode::MedianPlusOne, &parents, 10_000, FTL, 11, 0).unwrap(), 1_501, "the median of 1000..=2000");
        // the parents the node takes: min(count, height), the genesis included
        assert_eq!(parent_heights(1, 11), 0..1);
        assert_eq!(parent_heights(5, 11), 0..5);
        assert_eq!(parent_heights(11, 11), 0..11);
        assert_eq!(parent_heights(12, 11), 1..12);
        assert_eq!(parent_heights(100, 11), 89..100);
    }

    #[test]
    fn story_19_17_limit_stays_inside_the_limit_by_the_margin() {
        let parents = [100u64, 160, 220];
        let now = 10_000;
        assert_eq!(stamp_for(StampMode::Limit { margin_s: 5 }, &parents, now, FTL, 11, 0).unwrap(), now + FTL - 5);
        assert_eq!(stamp_for(StampMode::Limit { margin_s: 0 }, &parents, now, FTL, 11, 0).unwrap(), now + FTL, "the limit itself is legal");
        // a margin over the whole limit is refused, not wrapped
        assert!(stamp_for(StampMode::Limit { margin_s: now + FTL + 1 }, &parents, now, FTL, 11, 0).unwrap_err().contains("limit:"));
    }

    #[test]
    fn story_19_17_spacing_is_the_last_stamp_plus_s_and_never_under_the_median() {
        let parents = [1_000u64, 1_060, 1_120, 1_180, 1_240];
        assert_eq!(stamp_for(StampMode::Spacing { secs: 60 }, &parents, 100_000, FTL, 11, 0).unwrap(), 1_300);
        assert_eq!(stamp_for(StampMode::Spacing { secs: 1 }, &parents, 100_000, FTL, 11, 0).unwrap(), 1_241);
        // parents out of order (legal on a chain): the last plus S can be at or under the median, and is then refused
        let e = stamp_for(StampMode::Spacing { secs: 1 }, &[1_000, 5_000, 5_000, 900], 100_000, FTL, 11, 0).unwrap_err();
        assert!(e.contains("at or under the median"), "{e}");
        assert!(stamp_for(StampMode::Spacing { secs: 0 }, &[1_000], 100_000, FTL, 11, 0).unwrap_err().contains("at or under the median"));
    }

    #[test]
    fn story_19_17_a_mode_that_would_make_an_illegal_stamp_is_refused_not_clamped() {
        // the clock is behind the chain: median + 1 is over the limit
        let parents = [50_000u64, 50_060, 50_120];
        let e = stamp_for(StampMode::MedianPlusOne, &parents, 40_000, FTL, 11, 0).unwrap_err();
        assert!(e.contains("over the limit"), "{e}");
        // spacing past the limit
        let e = stamp_for(StampMode::Spacing { secs: 10_000 }, &[1_000, 1_060], 2_000, FTL, 11, 0).unwrap_err();
        assert!(e.contains("over the limit") && e.contains("spacing:10000"), "{e}");
        // the limit under the median (a chain stamped ahead of this clock)
        let e = stamp_for(StampMode::Limit { margin_s: 5 }, &[90_000, 90_060, 90_120], 80_000, FTL, 11, 0).unwrap_err();
        assert!(e.contains("at or under the median"), "{e}");
        // no parent to take a median of
        assert!(stamp_for(StampMode::MedianPlusOne, &[], 1_000, FTL, 11, 0).unwrap_err().contains("no parent stamp"));
    }

    #[test]
    fn a_stamp_too_far_below_the_highest_parent_is_refused_not_clamped() {
        // the median is 1_060; the highest of the window decides, not the newest
        let (now, high) = (100_000, 1_061 + FTL);
        assert_eq!(stamp_for(StampMode::MedianPlusOne, &[1_000, high, 1_060], now, FTL, 11, 0).unwrap(), 1_061, "the limit itself is legal");
        let e = stamp_for(StampMode::MedianPlusOne, &[1_000, high + 1, 1_060], now, FTL, 11, 0).unwrap_err();
        assert!(e.contains("below the highest") && e.contains("1062"), "{e}");
        // a stamp outside the window does not count
        let mut parents = vec![50_000];
        parents.extend([1_000; 11]);
        assert_eq!(stamp_for(StampMode::MedianPlusOne, &parents, now, FTL, 11, 0).unwrap(), 1_001);
    }

    #[test]
    fn story_19_17_the_default_mode_leaves_the_template_untouched() {
        // whatever the parents and the clock say, `template` is the template's stamp and edits nothing
        for (parents, now) in [(&[][..], 0u64), (&[u64::MAX][..], 1), (&[5, 6, 7][..], 1_000_000)] {
            assert_eq!(stamp_for(StampMode::Template, parents, now, FTL, 11, 1_234).unwrap(), 1_234);
        }
        assert!(!StampMode::Template.edits_the_block());
        assert!(StampMode::MedianPlusOne.edits_the_block() && StampMode::Limit { margin_s: 5 }.edits_the_block() && StampMode::Spacing { secs: 1 }.edits_the_block());
        // the JSON line of a template block says so
        let line = with_stamp_fields(json!({"height": 3}), 1_234, StampMode::Template, None);
        assert_eq!(line["stamp_mode"], "template");
    }

    #[test]
    fn story_19_17_the_json_line_carries_the_achieved_difficulty_and_the_stamp() {
        let base = json!({"pow_path": "randomx-light", "height": 7, "hash": "ab"});
        let line = with_stamp_fields(base.clone(), 1_789_711_260, StampMode::Spacing { secs: 60 }, Some(4_321));
        assert_eq!(line["stamp"], 1_789_711_260u64);
        assert_eq!(line["stamp_mode"], "spacing:60");
        assert_eq!(line["achieved"], 4_321u64);
        // additive: every field already there is unchanged
        for (k, v) in base.as_object().unwrap() {
            assert_eq!(&line[k], v, "{k}");
        }
        // no solver, no achieved difficulty: null, never a made-up number
        assert!(with_stamp_fields(base, 1, StampMode::MedianPlusOne, None)["achieved"].is_null());
        // the probe line names every field the driver reads
        let p = probe_line(12, 3, &[0xab; 32], 1_000, &[10, 20, 30], FTL, 11);
        for k in ["height", "target_difficulty", "tip_hash", "template_stamp", "median_stamp", "future_time_limit", "median_count", "parent_stamps"] {
            assert!(!p[k].is_null(), "{k}");
        }
        assert_eq!(p["median_stamp"], 20);
        assert_eq!(p["tip_hash"], "ab".repeat(32));
    }

    /// A real engine (the chain-model host on LMDB, LocalNet at difficulty 1) under the rules the miner builds (`builder(network).build()`).
    fn engine(dir: &tempfile::TempDir) -> (BaseNodeConsensusManager, Arc<dyn ChainModelDriver>) {
        let rules = BaseNodeConsensusManager::builder(NET).build().unwrap();
        let host = ChainModelHost::start(NET, rules.clone(), dir.path(), LMDBConfig::default(), tari_core::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
        ChainModelDriver::apply_genesis(&host).unwrap();
        (rules, Arc::new(host))
    }

    #[test]
    fn story_19_17_the_template_hash_check_refuses_a_disagreeing_tool() {
        assert!(check_template_hash([4u8; 32], &[4u8; 32]).is_ok());
        let e = check_template_hash([4u8; 32], &[5u8; 32]).unwrap_err();
        assert!(e.contains("disagree") && e.contains(&"05".repeat(32)), "{e}");
        assert!(check_template_hash([4u8; 32], &[]).is_err(), "an older node's empty hash is no match");
    }

    /// The node's own template, restamped through `restamp_block!` (the miner's path), mined and submitted to a real engine.
    #[tokio::test]
    async fn story_19_17_a_new_stamp_needs_a_new_merge_mining_hash() {
        let dir = tempfile::tempdir().unwrap();
        let (rules, driver) = engine(&dir);
        let constants = rules.consensus_constants(1);
        let (ftl, count) = (constants.future_time_limit_seconds(), constants.median_timestamp_count());
        let coinbase = |n: u8| {
            let mut pk = vec![0u8; 32];
            pk[31] = n;
            ProtoCoinbase { pk, tag_field: vec![n; 32] }
        };
        for (n, mode) in [(1u8, StampMode::MedianPlusOne), (2, StampMode::Spacing { secs: 60 }), (3, StampMode::Limit { margin_s: 5 })] {
            let answer = template(Some(driver.clone()), coinbase(n)).await.expect("template");
            let mut block = answer.block.expect("block");
            let header = block.header.clone().expect("header");
            let template_stamp = header.timestamp;
            // the parents, read as the miner reads them (the node's own header-range answer)
            let range = parent_heights(header.height, count);
            let headers = if range.start.max(1) < range.end {
                agc_header_range::respond(Some(driver.clone()), NET, tari_rpc::AgcHeaderRangeRequest { start_height: range.start.max(1), end_height: range.end })
                    .await
                    .expect("headers")
                    .headers
            } else {
                Vec::new()
            };
            let parents = stamps_of_headers(NET, header.height, &header.prev_hash, count, agc_genesis_timestamp(NET), &headers).expect("parents");
            assert_eq!(parents.len() as u64, header.height.min(count as u64));
            let stamp = stamp_for(mode, &parents, now_secs().unwrap(), ftl, count, template_stamp).expect("a legal stamp");
            assert_ne!(stamp, template_stamp, "{}: the mode moved the stamp", mode.name());
            let old_hash = crate::merge_mining_hash_of(&block, NET).unwrap();
            check_template_hash(old_hash, &answer.merge_mining_hash).expect("the miner and the node agree on the unedited template");
            let new_hash = crate::restamp_block!(block, stamp, NET).unwrap();
            assert_eq!(block.header.as_ref().unwrap().timestamp, stamp);
            assert_ne!(new_hash, old_hash, "the stamp is in the mining hash");
            // mined with the template's hash: refused (the tag commits to another header)
            let (stale, _) = build_pow(&rules, header.height, old_hash, MoneroTemplate::canned().unwrap()).unwrap();
            let refused = submit(Some(driver.clone()), crate::with_pow_data(block.clone(), stale).unwrap()).await.expect_err("the old hash");
            assert!(!refused.message().is_empty());
            // mined with the edited header's hash: applied, with the mode's stamp
            let (pow, _) = build_pow(&rules, header.height, new_hash, MoneroTemplate::canned().unwrap()).unwrap();
            let ok = submit(Some(driver.clone()), crate::with_pow_data(block, pow).unwrap()).await.expect("the node accepts the restamped block");
            assert_eq!(ok.height, header.height);
            let kept = agc_header_range::respond(Some(driver.clone()), NET, tari_rpc::AgcHeaderRangeRequest { start_height: ok.height, end_height: ok.height + 1 })
                .await
                .unwrap()
                .headers;
            assert_eq!(PrunedHeader::decode(&kept[0]).unwrap().0.timestamp.as_u64(), stamp, "{}", mode.name());
        }
    }

    /// Item 10 of the review: the previous block's proof, cut from the node's own served canonical bytes (`GetAgcBlockRange`'s handler) and checked
    /// against its own stripped header (`GetAgcHeaderRange`'s), is the proof that was attached; one changed byte of the stripped header's digest, or
    /// of the block, is refused. (Here and not in the forge's example: only the crate's own tests reach the chain-model host.)
    #[tokio::test]
    async fn story_19_17_the_previous_blocks_proof_is_cut_from_the_nodes_own_bytes_and_checked_against_its_stripped_header() {
        let dir = tempfile::tempdir().unwrap();
        let (rules, driver) = engine(&dir);
        let answer = template(Some(driver.clone()), ProtoCoinbase { pk: { let mut pk = vec![0u8; 32]; pk[31] = 1; pk }, tag_field: vec![1; 32] }).await.unwrap();
        let block = answer.block.expect("block");
        let mm = crate::merge_mining_hash_of(&block, NET).unwrap();
        let (pow, _) = build_pow(&rules, 1, mm, MoneroTemplate::canned().unwrap()).unwrap();
        let ok = submit(Some(driver.clone()), crate::with_pow_data(block, pow.clone()).unwrap()).await.expect("applied");
        assert_eq!(ok.height, 1);
        let served = crate::grpc::agc_digest_routes::respond_range(Some(driver.clone()), tari_rpc::AgcRangeRequest { start_height: 1, end_height: 2 })
            .await
            .unwrap()
            .blocks;
        let bytes = served.into_iter().find(|b| b.height == 1).expect("block 1 served").block;
        let stripped = agc_header_range::respond(Some(driver.clone()), NET, tari_rpc::AgcHeaderRangeRequest { start_height: 1, end_height: 2 })
            .await
            .unwrap()
            .headers
            .remove(0);
        assert_eq!(pow_data_of_block_bytes(NET, &bytes, &stripped).unwrap(), pow, "the proof attached, cut from the node's bytes");
        // the digest is compared: one byte of it changed is refused
        let mut other_digest = stripped.clone();
        other_digest[HEADER_HEAD_BYTES + 1] ^= 1;
        assert!(pow_data_of_block_bytes(NET, &bytes, &other_digest).is_err(), "the stripped header's proof digest");
        // and so is a block whose proof was changed (its header no longer gives that digest), and a short stripped header
        let at = HEADER_HEAD_BYTES + 1 + 4 + 10;
        let mut other_block = bytes.clone();
        other_block[at] ^= 1;
        assert!(pow_data_of_block_bytes(NET, &other_block, &stripped).is_err(), "a changed proof byte");
        assert!(pow_data_of_block_bytes(NET, &bytes, &stripped[1..]).is_err());
    }

    /// The review's check of the parents' guard: `stamps_of_headers` takes the node's own header range only when it runs on without a gap, links,
    /// and ends at the block the template extends; a range that does not is refused (the last, with `TIP_MOVED`, the one the miner asks again on).
    #[tokio::test]
    async fn story_19_17_parents_that_skip_do_not_link_or_end_elsewhere_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let (rules, driver) = engine(&dir);
        let count = rules.consensus_constants(1).median_timestamp_count();
        for n in 1u8..=3 {
            let answer = template(Some(driver.clone()), ProtoCoinbase { pk: { let mut pk = vec![0u8; 32]; pk[31] = n; pk }, tag_field: vec![n; 32] }).await.unwrap();
            let block = answer.block.expect("block");
            let mm = crate::merge_mining_hash_of(&block, NET).unwrap();
            let (pow, _) = build_pow(&rules, u64::from(n), mm, MoneroTemplate::canned().unwrap()).unwrap();
            submit(Some(driver.clone()), crate::with_pow_data(block, pow).unwrap()).await.expect("applied");
        }
        let headers = agc_header_range::respond(Some(driver.clone()), NET, tari_rpc::AgcHeaderRangeRequest { start_height: 1, end_height: 4 })
            .await
            .unwrap()
            .headers;
        assert_eq!(headers.len(), 3);
        let decoded: Vec<PrunedHeader> = headers.iter().map(|h| PrunedHeader::decode(h).unwrap().0).collect();
        let tip = decoded[2].hash_for_network(NET).to_vec();
        let genesis = agc_genesis_timestamp(NET);
        let of = |hs: &[Vec<u8>], prev: &[u8]| stamps_of_headers(NET, 4, prev, count, genesis, hs);
        // the honest range: the genesis and the three blocks
        let ok = of(&headers, &tip).expect("the honest parents");
        assert_eq!(ok, [genesis, decoded[0].timestamp.as_u64(), decoded[1].timestamp.as_u64(), decoded[2].timestamp.as_u64()]);
        // a template on another tip: refused with TIP_MOVED
        let other = decoded[1].hash_for_network(NET).to_vec();
        assert!(of(&headers, &other).unwrap_err().contains(TIP_MOVED));
        // a gap (height 2 dropped), one header short, an extra header, trailing bytes: refused
        assert!(of(&[headers[0].clone(), headers[2].clone()], &tip).is_err(), "a gap");
        assert!(of(&headers[..2], &tip).is_err(), "one short");
        assert!(of(&[headers.clone(), vec![headers[2].clone()]].concat(), &tip).is_err(), "one extra");
        let mut trailing = headers.clone();
        trailing[1].push(0);
        assert!(of(&trailing, &tip).unwrap_err().contains("after it"), "trailing bytes");
        // a header that does not link to the one below it (its prev_hash names another block): refused
        let mut unlinked = decoded[2].clone();
        unlinked.prev_hash = decoded[0].hash_for_network(NET);
        let e = of(&[headers[0].clone(), headers[1].clone(), unlinked.encode()], &unlinked.hash_for_network(NET).to_vec()).unwrap_err();
        assert!(e.contains("does not link"), "{e}");
    }
}
