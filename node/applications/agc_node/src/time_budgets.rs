// Copyright 2026. The AggoraCoin Project
//
// Story 16.29 (D-823): **a time budget is tested against the work it bounds, on the slowest supported machine.** DW-969 was one: Story 1.25 doubled `MAX_BRANCH_LEN` and
// a wiped node's first credit (1,440 RandomX checks) no longer fitted D-216's 15 s, and no test held the two numbers together. Each relation below reads BOTH sides
// from the code (the limit by path, never a copy) and the cost of one unit of work from a named `MEASURED_*` constant whose profile is in its name. A move of
// either side turns a named `time_budget_*` test red, or breaks the build on a `const` assertion.
//
// ⛔ Node policy, never consensus: no validity rule, no genesis byte, no `docs/mechanisms.md` section 2 constant here. If a relation can only be met by moving a
// section 2 constant (`MAX_REWIND_DEPTH`, `MAX_BRANCH_LEN`), STOP and hand it to the main machine and the room. `[CANDIDATE]`; nothing clears I-9.
//
// The slowest supported profile is the room's working default until the founder rules otherwise (a P5 question, Story 16.29 T5): RandomX verify WITHOUT JIT, and the THIN
// link of D-822 (10 Mbit down, 2 Mbit up, 50 ms one way). Costs are COLD (a fresh factory, a fresh cache, the VM build counted, distinct inputs).
#![allow(dead_code)]

use std::time::Duration;

use tari_core::{
    base_node::sync::agc_sync::{BLOCK_PIECE_BYTES, HEADER_GATE_CHUNK, MAX_AGC_SYNC_HEADERS},
    chain_storage::chain_model_watchdog::CHAIN_MODEL_STALL,
    validation::payment::PAIR_WIRE_LEN,
};

use crate::{
    agc_block_relay::SEND_DEADLINE as BLOCK_SEND_DEADLINE,
    agc_peer_sync::{REQUEST_DEADLINE, TIP_TIMEOUT},
    agc_relay::{MAX_ATTEMPTS, RETRY_DELAY, RETRY_WINDOW, SEND_DEADLINE as ITEM_SEND_DEADLINE},
    agc_sync_gate::{sync_ceiling, PER_BLOCK_BUDGET, ZERO_WORK_LIMIT},
};

// ---- the measured costs (a literal is allowed here and only here) ------------------------------------------------------------------------------------------------
/// One cold RandomX light-mode hash WITHOUT JIT (`FLAG_DEFAULT`), microseconds: the slowest p99 of three runs on the server `server` (Intel i7-8700, 2026-11-16, N = 200 each),
/// `bench/randomx_verify/results/server-20261116.txt` (283,123 us), rounded up. ⚠️ The main machine's file is not committed yet; the pin becomes the slower machine's p99 when it is.
pub const MEASURED_RX_LIGHT_HASH_NOJIT_US: u64 = 284_000;
/// Building one VM (cache init + VM) WITHOUT JIT, the same runs (worst p99 546,550 us), rounded up.
pub const MEASURED_RX_VM_BUILD_NOJIT_US: u64 = 550_000;
/// The same two WITH JIT (the recommended flags), recorded beside them: worst p99 12,871 us and 360,397 us, rounded up. They do not bind a relation.
pub const MEASURED_RX_LIGHT_HASH_JIT_US: u64 = 13_000;
pub const MEASURED_RX_VM_BUILD_JIT_US: u64 = 365_000;
/// One PLONK payment verification, p99, microseconds (Story 14.5, `plonk-verifier/README.md`: 1.9 ms median, 2.8 ms p99 in process). The same figure as the junk-defence module's own
/// `MEASURED_VERIFY_P99_US`; it is pinned again here only because a reachability guard keeps live node files from naming that module. S6 (the admission
/// budget against its CPU share) is held by that module's own `const` assertions, which break the build.
pub const MEASURED_PLONK_VERIFY_P99_US: u64 = 2_800;
/// Rewinding one EMPTY block, microseconds: 5.0-5.1 s for 720 empty blocks (Story 12.27, `testnet/results/story-12-27/vikram-attack.md`), 7,100 us. ⚠️ Real blocks are NOT measured
/// (DW-976): a block with payments costs more, so S5 is a floor of the truth.
pub const MEASURED_REWIND_EMPTY_BLOCK_US: u64 = 7_100;
/// One P2Pool-main median header on the wire, bytes: the 155 B stripped header with its 32 B `H(pow_data)` swapped for the median `pow_data` of 2,142 B plus its 4 B length
/// (`docs/design.md` section 9, Story 15.2's table: 2,106 B saved at the median of 43 outputs, plus 36). Rounded up. A nano pool is 18,166 and a mini pool 31,146 B more.
pub const HEADER_WIRE_BYTES_P2POOL_MAIN: u64 = 2_300;
/// The same for P2Pool mini (703 outputs, 31,146 + 36 + 123 + 4 B), rounded up.
pub const HEADER_WIRE_BYTES_P2POOL_MINI: u64 = 31_400;

// ---- the slowest link: THIN (D-822 Q-2). `testnet/scripts/test_link_shaper.py` holds these equal to `link_shaper.py`'s profile table. -----------------------------------
pub const SLOWEST_LINK_DOWN_BPS: u64 = 10_000_000;
pub const SLOWEST_LINK_UP_BPS: u64 = 2_000_000;
/// ONE WAY, in milliseconds (`Profile.delay_s`).
pub const SLOWEST_LINK_DELAY_MS: u64 = 50;

// ---- assumptions about the node, named so a reader can disagree --------------------------------------------------------------------------------------------------
/// Cores a node verifies payments on (`docs/design.md` section 9 sizes a billion wallets on "~4 cores").
pub const NODE_VERIFY_CORES: u64 = 4;
/// The payments in the block `docs/design.md` section 9 sizes a billion wallets on (23,148 payments at the 60 s block: 18.0 MB at the 778 B the document sized it on, 17.4 MB at the 751 B payment of Story 24.7a).
pub const SIZING_BLOCK_PAYMENTS: u64 = 23_148;
/// Round trips before the first header byte of a sync: the tip poll, the locator, the split search (bisection) and the first header request.
pub const SYNC_SETUP_RTTS: u64 = 8;
/// The wire frame a reply must fit (`RPC_MAX_FRAME_SIZE`, 6 MiB), repeated here only as the unit of a header fetch round.
const RPC_FRAME_BYTES: u64 = 6 * 1024 * 1024;

pub const fn rtt_us() -> u64 {
    2 * SLOWEST_LINK_DELAY_MS * 1_000
}
pub const fn down_us(bytes: u64) -> u64 {
    bytes * 8 * 1_000_000 / SLOWEST_LINK_DOWN_BPS
}
pub const fn up_us(bytes: u64) -> u64 {
    bytes * 8 * 1_000_000 / SLOWEST_LINK_UP_BPS
}
const fn div_ceil(a: u64, b: u64) -> u64 {
    (a + b - 1) / b
}

/// The time to fetch `MAX_AGC_SYNC_HEADERS` headers of `header_bytes` each: the bytes on the link plus one round trip a reply frame.
pub const fn header_fetch_us(header_bytes: u64) -> u64 {
    let total = MAX_AGC_SYNC_HEADERS * header_bytes;
    down_us(total) + div_ceil(total, RPC_FRAME_BYTES) * rtt_us()
}

/// S1: the time to the FIRST credit of a first round: setup round trips, the whole header fetch, the VM build, and `chunk` hashes (the first call of the gate).
pub const fn first_credit_us(chunk: u64, header_bytes: u64) -> u64 {
    SYNC_SETUP_RTTS * rtt_us() + header_fetch_us(header_bytes) + MEASURED_RX_VM_BUILD_NOJIT_US + chunk * MEASURED_RX_LIGHT_HASH_NOJIT_US
}

/// S2: the longest single gate call (it runs on `spawn_blocking`; Heiko's read takes the gate call alone, not queued calls on the chain-model thread): the VM build and `chunk` hashes.
pub const fn gate_call_us(chunk: u64) -> u64 {
    MEASURED_RX_VM_BUILD_NOJIT_US + chunk * MEASURED_RX_LIGHT_HASH_NOJIT_US
}

/// S3: fetching and applying one block of `block_bytes`: the bytes down the link (two round trips), then its payments verified on `NODE_VERIFY_CORES`.
pub const fn block_us(block_bytes: u64) -> u64 {
    let payments = block_bytes / PAIR_WIRE_LEN as u64;
    down_us(block_bytes) + 2 * rtt_us() + payments * MEASURED_PLONK_VERIFY_P99_US / NODE_VERIFY_CORES
}

const fn us(d: Duration) -> u64 {
    d.as_micros() as u64
}

// ---- the rows that are pure arithmetic: a move of a number breaks the build ---------------------------------------------------------------------------------------
// R3: the retries of one item fit the retry window: (MAX_ATTEMPTS - 1) x (SEND_DEADLINE + RETRY_DELAY) <= RETRY_WINDOW (21 s <= 30 s).
const _: () = assert!(
    (MAX_ATTEMPTS as u64 - 1) * (us(ITEM_SEND_DEADLINE) + us(RETRY_DELAY)) <= us(RETRY_WINDOW),
    "R3: every attempt of an item must fit the retry window"
);
// Story 20.4: the minimum byte rate of a piece stream (`agc_sync_gate::piece_pace`: one full piece for each `PER_BLOCK_BUDGET`) is one the slowest supported upload
// carries, so an honest server on that link is never cut by it.
const _: () = assert!(
    BLOCK_PIECE_BYTES as u64 * 8 <= SLOWEST_LINK_UP_BPS * PER_BLOCK_BUDGET.as_secs(),
    "one full piece must cross the slowest upload within one PER_BLOCK_BUDGET"
);
// The chunk is at most one round's headers.
const _: () = assert!(HEADER_GATE_CHUNK <= MAX_AGC_SYNC_HEADERS);
// The deadlines sit under the sync timeout they are nested in (their own doc comments say so).
const _: () = assert!(us(ITEM_SEND_DEADLINE) < us(crate::agc_peer_sync::SYNC_TIMEOUT) && us(BLOCK_SEND_DEADLINE) < us(crate::agc_peer_sync::SYNC_TIMEOUT));

#[cfg(test)]
mod tests {
    use tari_core::base_node::sync::agc_sync::HEADER_ASK_BATCH;

    use super::*;

    fn s(us: u64) -> String {
        format!("{:.2} s", us as f64 / 1e6)
    }

    /// Prints one row and returns whether `need <= limit`.
    fn row(name: &str, need: u64, limit: u64) -> bool {
        let ok = need <= limit;
        println!(
            "{name}: need {} <= limit {}: {} (margin {})",
            s(need),
            s(limit),
            if ok { "HOLDS" } else { "VIOLATED" },
            if limit >= need { s(limit - need) } else { format!("-{}", s(need - limit)) }
        );
        ok
    }

    /// The largest chunk S1 allows (printed, and the number the mutant runner's "one past the bound" row uses).
    fn max_chunk_s1() -> u64 {
        let mut c = 0;
        while first_credit_us(c + 1, HEADER_WIRE_BYTES_P2POOL_MAIN) <= us(ZERO_WORK_LIMIT) / 2 {
            c += 1;
        }
        c
    }

    /// The worst `key` over EVERY `RX` line of EVERY file in `bench/randomx_verify/results/` for exactly `profile` (a file for another machine, committed later,
    /// binds the pins the moment it exists). Read at test time: `include_str!` cannot glob.
    fn worst(profile: &str, key: &str) -> u64 {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/randomx_verify/results");
        let mut worst = None::<u64>;
        let mut files = 0;
        for entry in std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display())) {
            let path = entry.expect("dir entry").path();
            if !path.is_file() {
                continue;
            }
            files += 1;
            let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
            for line in text.lines().filter(|l| l.starts_with("RX ")) {
                let field = |k: &str| line.split_whitespace().find_map(|w| w.strip_prefix(&format!("{k}=")));
                if field("profile") != Some(profile) {
                    continue;
                }
                let v = field(key)
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or_else(|| panic!("{}: an RX {profile} line without a numeric {key}: {line}", path.display()));
                worst = Some(worst.map_or(v, |w| w.max(v)));
            }
        }
        worst.unwrap_or_else(|| panic!("no `RX profile={profile}` line with {key} in {files} file(s) of {}", dir.display()))
    }

    #[test]
    fn time_budget_pins_are_the_committed_results() {
        for (profile, key, pin) in [
            ("nojit", "hash_p99_us", MEASURED_RX_LIGHT_HASH_NOJIT_US),
            ("nojit", "build_p99_us", MEASURED_RX_VM_BUILD_NOJIT_US),
            ("jit", "hash_p99_us", MEASURED_RX_LIGHT_HASH_JIT_US),
            ("jit", "build_p99_us", MEASURED_RX_VM_BUILD_JIT_US),
        ] {
            let w = worst(profile, key);
            println!("pin {profile} {key}: worst committed {w} us, pin {pin} us");
            assert!(
                pin >= w,
                "{profile} {key}: the pin ({pin} us) is below the worst p99 in bench/randomx_verify/results/ ({w} us): re-pin from the slowest machine's file"
            );
            assert!(
                pin * 100 <= w * 105,
                "{profile} {key}: the pin ({pin} us) is more than 5 % above the worst committed p99 ({w} us): re-pin from the files"
            );
        }
    }

    /// S1: the first credit of a first round (setup, the 1,440-header fetch, the VM build and one chunk) fits half of D-216's 15 s.
    #[test]
    fn time_budget_s1_first_credit_fits_half_the_zero_work_limit() {
        let max = max_chunk_s1();
        println!("S1: largest chunk allowed {max} (HEADER_GATE_CHUNK is {HEADER_GATE_CHUNK})");
        assert!(
            max >= HEADER_GATE_CHUNK && max < 2 * HEADER_GATE_CHUNK,
            "S1 allows a chunk of at most {max}; HEADER_GATE_CHUNK is {HEADER_GATE_CHUNK}. The mutant row `HEADER_GATE_CHUNK=past-bound` (12 = {max} + 1) in constants_coupling_mutants.py must be re-read, and the margin stays under 2x"
        );
        assert!(
            row("S1 first credit (P2Pool main header, no JIT, THIN)", first_credit_us(HEADER_GATE_CHUNK, HEADER_WIRE_BYTES_P2POOL_MAIN), us(ZERO_WORK_LIMIT) / 2),
            "HEADER_GATE_CHUNK x t_rx + t_vm + t_fetch must fit ZERO_WORK_LIMIT / 2 (DW-969)"
        );
        // With JIT it is far inside; printed for the record.
        let jit = SYNC_SETUP_RTTS * rtt_us() + header_fetch_us(HEADER_WIRE_BYTES_P2POOL_MAIN) + MEASURED_RX_VM_BUILD_JIT_US + HEADER_GATE_CHUNK * MEASURED_RX_LIGHT_HASH_JIT_US;
        println!("S1 with JIT, for the record: {}", s(jit));
    }

    /// S1 for a peer whose blocks carry a mini pool's coinbase prefix. Headers are asked in batches of `HEADER_ASK_BATCH` and the gate reads the first batch when it is
    /// there, so the first credit waits for one batch. The whole round at once (about 41 s) would be far over the limit: the second assertion keeps that in view.
    #[test]
    fn time_budget_s1_header_fetch_p2pool_mini() {
        let batch = down_us(HEADER_ASK_BATCH * HEADER_WIRE_BYTES_P2POOL_MINI) + rtt_us();
        let first = SYNC_SETUP_RTTS * rtt_us() + batch + gate_call_us(HEADER_GATE_CHUNK);
        assert!(row("S1 first credit, one batch (P2Pool mini)", first, us(ZERO_WORK_LIMIT) / 2), "one batch of the largest headers must leave room for the first credit");
        assert!(!row("S1 first credit, the whole round (P2Pool mini)", first_credit_us(HEADER_GATE_CHUNK, HEADER_WIRE_BYTES_P2POOL_MINI), us(ZERO_WORK_LIMIT) / 2));
    }

    /// S1': the 15 s rule is a time to the FIRST credit only (DW-1031): `zero_armed` goes false once something verified.
    #[test]
    #[ignore = "DW-1031 (resolved by Story 20.11): the zero-work timer disarms at the first credit by design; the gap between later credits is bounded by the per-lane pace floor, which this source grep cannot see"]
    fn time_budget_s1_prime_every_chunk_is_under_the_limit() {
        let src = include_str!("agc_peer_sync.rs");
        assert!(!src.contains("zero_armed = false"), "the zero-work timer still disarms after the first credit: DW-1031");
    }

    /// S2: the longest single gate call fits half of `TIP_TIMEOUT` (the call runs on `spawn_blocking`; the chain-model thread is not free to answer a tip poll meanwhile).
    #[test]
    fn time_budget_s2_longest_gate_call_fits_half_the_tip_timeout() {
        assert!(row("S2 gate call (no JIT)", gate_call_us(HEADER_GATE_CHUNK), us(TIP_TIMEOUT) / 2), "the longest gate call must fit TIP_TIMEOUT / 2");
    }

    /// S3, the average block: `PER_BLOCK_BUDGET` holds a block at the median floor (27,230 B) fetched and applied on THIN.
    #[test]
    fn time_budget_s3_per_block_budget_holds_the_average_block() {
        let avg = phase1_math::MEDIAN_FLOOR_BYTES as u64;
        assert!(row("S3 average block (the median floor)", block_us(avg), us(PER_BLOCK_BUDGET)));
        // The whole declared sync under its ceiling: MAX_AGC_SYNC_HEADERS average blocks.
        assert!(row("S3 average over MAX_BRANCH_LEN", MAX_AGC_SYNC_HEADERS * block_us(avg), us(sync_ceiling(MAX_AGC_SYNC_HEADERS))));
    }

    /// S3, the worst case: one block at the ceiling is slow, not a ban (the sync is cut at its ceiling and the next poll continues), and it is far over a block's budget.
    #[test]
    #[ignore = "DW-975: a block at BLOCK_CEILING_BYTES takes about 57 s to fetch and apply on THIN against PER_BLOCK_BUDGET 5 s: slow, never a ban"]
    fn time_budget_s3_per_block_budget_holds_the_ceiling_block() {
        let ceiling = phase1_math::BLOCK_CEILING_BYTES as u64;
        assert!(row("S3 ceiling block", block_us(ceiling), us(PER_BLOCK_BUDGET)));
    }

    /// S4: a reply frame, an item send and a block push fit their deadlines on THIN.
    #[test]
    fn time_budget_s4_deadlines_hold_one_message_on_the_slowest_link() {
        assert!(row("S4 REQUEST_DEADLINE >= one full reply frame", down_us(RPC_FRAME_BYTES) + rtt_us(), us(REQUEST_DEADLINE)));
        assert!(
            row("S4 relay SEND_DEADLINE >= connect (4 RTT) + one payment up", 4 * rtt_us() + up_us(PAIR_WIRE_LEN as u64), us(ITEM_SEND_DEADLINE)),
            "an item send"
        );
        // A block push is an ANNOUNCEMENT: the header and an 8 B short id a payment (D-815 section 2); a full block is the fallback (next test).
        let announcement = HEADER_WIRE_BYTES_P2POOL_MAIN + 8 * SIZING_BLOCK_PAYMENTS;
        assert!(row("S4 block SEND_DEADLINE >= compact announcement at the sizing block", 4 * rtt_us() + up_us(announcement), us(BLOCK_SEND_DEADLINE)));
        let floor = phase1_math::MEDIAN_FLOOR_BYTES as u64;
        assert!(row("S4 block SEND_DEADLINE >= a full block at the median floor", 4 * rtt_us() + up_us(floor), us(BLOCK_SEND_DEADLINE)));
    }

    /// S4, the fallback: a FULL block pushed to a peer that cannot rebuild a compact one, at the sizing block, on THIN's 2 Mbit upload.
    #[test]
    #[ignore = "DW-975: a full 18 MB block is about 72 s of 2 Mbit upload against SEND_DEADLINE 10 s (the compact announcement is the live path)"]
    fn time_budget_s4_full_block_push_at_the_sizing_block() {
        assert!(row("S4 full block push at 23,148 payments", 4 * rtt_us() + up_us(SIZING_BLOCK_PAYMENTS * PAIR_WIRE_LEN as u64), us(BLOCK_SEND_DEADLINE)));
    }

    /// S5: the chain-model watchdog is at least ten times the longest silent rewind (`MAX_REWIND_DEPTH` blocks, equal to `MAX_AGC_SYNC_HEADERS` by definition).
    #[test]
    fn time_budget_s5_watchdog_is_ten_times_the_longest_rewind() {
        let rewind = MAX_AGC_SYNC_HEADERS * MEASURED_REWIND_EMPTY_BLOCK_US;
        assert!(row("S5 10 x rewind of MAX_REWIND_DEPTH empty blocks", 10 * rewind, us(CHAIN_MODEL_STALL)), "CHAIN_MODEL_STALL must stay at least 10 x the longest rewind");
    }

    /// R1: the relay's concurrent sends cover the offered load: `items/s x (peers - 1) x t_send_p99 <= MAX_CONCURRENT_SENDS`. `t_send` has never been measured.
    #[test]
    #[ignore = "DW-976: no t_send histogram exists until Story 4.8's two-host run, so the relation has no committed per-unit cost"]
    fn time_budget_r1_concurrent_sends_cover_the_offered_load() {
        let measured_send_p99_us: Option<u64> = None;
        assert!(measured_send_p99_us.is_some(), "no committed t_send p99");
    }

    /// R3: the retries of an item fit the retry window (also a `const` assertion above, so a move breaks the build; this prints the margin).
    #[test]
    fn time_budget_r3_retries_fit_the_retry_window() {
        let need = (MAX_ATTEMPTS as u64 - 1) * (us(ITEM_SEND_DEADLINE) + us(RETRY_DELAY));
        assert!(row("R3 retries", need, us(RETRY_WINDOW)));
    }

    /// The sync ceiling is read from the code, and the zero-work limit is the 15 s of D-216 (a change of it is a decision, named here so the S1 and S2 figures are re-read).
    #[test]
    fn time_budget_the_limits_are_the_ones_the_relations_were_read_against() {
        println!(
            "ZERO_WORK_LIMIT {:?}, TIP_TIMEOUT {:?}, REQUEST_DEADLINE {:?}, PER_BLOCK_BUDGET {:?}, CHAIN_MODEL_STALL {:?}, MAX_AGC_SYNC_HEADERS {}, HEADER_GATE_CHUNK {}",
            ZERO_WORK_LIMIT, TIP_TIMEOUT, REQUEST_DEADLINE, PER_BLOCK_BUDGET, CHAIN_MODEL_STALL, MAX_AGC_SYNC_HEADERS, HEADER_GATE_CHUNK
        );
        assert!(HEADER_GATE_CHUNK >= 1 && HEADER_GATE_CHUNK <= MAX_AGC_SYNC_HEADERS);
    }
}
