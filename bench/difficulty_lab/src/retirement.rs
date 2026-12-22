//! Story 19.20 (D-834): the checkpoint-retirement threshold `H`, computed from a Monero block header. `[RESEARCH-GRADE]` `[CANDIDATE]`.
//!
//! The tool computes what `docs/security/launch-security.md` section A.3 defines and defines nothing: `D_M` is the `difficulty` of the Monero block `B_g`
//! (the reply of `get_block_header_by_height`, NOT `get_info`'s, which is the next block's), `B_g` at least 10 blocks below Monero's tip, and
//! `H = floor(D_M / 4)`: 50 % of Monero's hashrate in AGC's units, AGC at a 60 s target against Monero's 120 s. The target is read from the node.
//! It also checks the genesis sanity line of A.3 item 4, `10 x min_difficulty <= H`, with the floor read from the node. No JSON crate: the
//! reply is flat enough to read by key, and a key is matched with its quotes so `wide_difficulty` never answers for `difficulty`.

use crate::attack_cost::MONERO_TARGET_SECS;
use crate::Constants;

/// A block must be at least this far below Monero's tip (section A.3 item 2), so a Monero reorg cannot change `D_M`.
pub const MIN_DEPTH: u64 = 10;

#[derive(Debug, PartialEq, Eq)]
pub struct Threshold {
    pub height: u64,
    pub hash: String,
    pub monero_difficulty: u128,
    pub h: u128,
}

fn field<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let pat = format!("\"{key}\":");
    let at = s.find(&pat)? + pat.len();
    let rest = s[at..].trim_start();
    let end = rest.find([',', '}', '\n']).unwrap_or(rest.len());
    Some(rest[..end].trim().trim_matches('"'))
}

fn num(s: &str, key: &str) -> Result<u128, String> {
    let v = field(s, key).ok_or_else(|| format!("no `{key}` in the header"))?;
    match v.strip_prefix("0x") {
        Some(hex) => u128::from_str_radix(hex, 16),
        None => v.parse::<u128>(),
    }
    .map_err(|_| format!("`{key}` is not a number (or exceeds 128 bits): {v}"))
}

/// A field that must fit a `u64`: refused, never truncated.
fn num64(s: &str, key: &str) -> Result<u64, String> {
    let v = num(s, key)?;
    u64::try_from(v).map_err(|_| format!("`{key}` exceeds u64: {v}"))
}

/// `json`: the reply of `get_block_header_by_height` (or `_by_hash`). `tip_height`: Monero's tip when known; with it the depth is checked
/// from the tip, without it from the header's own `depth` field. Every field is required and every malformed one is refused.
pub fn threshold_from_header(json: &str, tip_height: Option<u64>, c: &Constants) -> Result<Threshold, String> {
    let at = json.find("\"block_header\"").ok_or("not a get_block_header_* reply: no `block_header` (get_info's `difficulty` is the NEXT block's, section A.3 item 2)")?;
    let h = &json[at..];
    match field(h, "orphan_status") {
        Some("false") => {}
        Some("true") => return Err("the block is an orphan".into()),
        Some(other) => return Err(format!("`orphan_status` is neither true nor false: {other}")),
        None => return Err("no `orphan_status` in the header: it must say `false`".into()),
    }
    let height = num64(h, "height")?;
    let depth = match tip_height {
        Some(tip) => tip.checked_sub(height).ok_or("the block is above the stated tip")?,
        None => num64(h, "depth")?,
    };
    if depth < MIN_DEPTH {
        return Err(format!("B_g is {depth} blocks below the tip; section A.3 needs at least {MIN_DEPTH}"));
    }
    let low = num64(h, "difficulty")? as u128;
    let top = num64(h, "difficulty_top64")? as u128;
    let d_m = (top << 64) | low;
    if let Some(w) = field(h, "wide_difficulty") {
        let wide = match w.strip_prefix("0x") {
            Some(hex) => u128::from_str_radix(hex, 16),
            None => w.parse::<u128>(),
        }
        .map_err(|_| format!("`wide_difficulty` is not a number: {w}"))?;
        if wide != d_m {
            return Err(format!("difficulty ({d_m}) and wide_difficulty ({wide}) disagree"));
        }
    }
    if d_m == 0 {
        return Err("difficulty is zero".into());
    }
    let hash = field(h, "hash").ok_or("no `hash` in the header")?.to_string();
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("`hash` is not 64 hex characters: {hash}"));
    }
    // 50 % of Monero's hashrate in AGC's units: H = D_M * (AGC target) / (2 * Monero target), floored once (= floor(D_M / 4) at 60 s and 120 s).
    let thr = d_m
        .checked_mul(c.target_time as u128)
        .ok_or("D_M times the block target overflows 128 bits")?
        / (2 * MONERO_TARGET_SECS as u128);
    let need = 10 * c.min_difficulty as u128;
    if thr < need {
        return Err(format!("H = {thr} is below 10 x min_difficulty = {need}: the genesis sanity check of section A.3 item 4 would fail"));
    }
    Ok(Threshold { height, hash, monero_difficulty: d_m, h: thr })
}
