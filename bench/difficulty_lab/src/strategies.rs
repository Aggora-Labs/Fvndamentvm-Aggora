//! Story 19.1 (D-834): the strategies a real network meets. Each is a MEASUREMENT on [`Chain`], so on the node's real LWMA and the node's
//! own median; the thresholds live with the tests (`tests/difficulty_lab.rs`). `[CANDIDATE]` `[SIMULATION]`.

use crate::{dr9_with, Chain, Constants, Solve, Stamp, Want, GENESIS_STAMP};

/// The launch hashrate `docs/security/launch-security.md` ASSUMES (never measured: DW-515). The base of the hopping, stall, ramp and selfish runs.
pub const LAUNCH_HASHRATE: f64 = 100_000.0;

pub(crate) fn settled(c: Constants, hashrate: f64, seed: u64) -> Chain {
    let mut ch = Chain::new(c, GENESIS_STAMP, GENESIS_STAMP as f64, seed);
    ch.settle(hashrate, c.window + 1);
    ch
}

// ---------------------------------------------------------------- the hopping miner

pub const HOP_DROPS: [u32; 4] = [10, 100, 1_000, 10_000];
pub const HOP_PHASES: [usize; 4] = [10, 30, 90, 180];
/// On/off cycles in one hopping run.
pub const HOP_CYCLES: usize = 5;

#[derive(Debug, Clone)]
pub struct Hop {
    pub drop: u32,
    pub phase_blocks: usize,
    /// The longest first block after any departure, in seconds.
    pub worst_first_block_secs: f64,
    /// Over the on/off cycles: the longest stretch from a departure until the chain is back (expected block time under 2 targets) or the
    /// pool returns, whichever comes first.
    pub worst_slow_stretch_secs: f64,
    /// After one more on phase the pool leaves for good: the time until the chain is back.
    pub left_for_good_secs: f64,
    /// Over the on/off cycles: the mean block time of all blocks (pool on and off together).
    pub mean_block_secs: f64,
    pub refused_stamps: usize,
}

impl Hop {
    /// The figure the threshold reads.
    pub fn longest_outage_secs(&self) -> f64 {
        self.worst_slow_stretch_secs.max(self.left_for_good_secs)
    }
}

/// A pool of `(drop - 1)` x the base joins for `phase_blocks` blocks and leaves for `phase_blocks` blocks, so the total hashrate drops by
/// `drop` at every departure. Exact solves, true stamps.
pub fn hop(drop: u32, phase_blocks: usize) -> Hop {
    hop_with(Constants::mainnet(), drop, phase_blocks, Solve::Exact, 1)
}

/// The hopping miner on a copy of the constants, with exact or random solves.
pub fn hop_with(c: Constants, drop: u32, phase_blocks: usize, solve: Solve, seed: u64) -> Hop {
    let base = LAUNCH_HASHRATE;
    let high = base * drop as f64;
    let back = 2.0 * c.target_time as f64;
    let mut ch = settled(c, base, seed);
    let t0 = ch.clock;
    let mut worst_first = 0.0f64;
    let mut worst_slow = 0.0f64;
    for _ in 0..HOP_CYCLES {
        for _ in 0..phase_blocks {
            ch.mine(high, solve, Stamp::True);
        }
        let left = ch.clock;
        let mut back_after = None;
        for i in 0..phase_blocks {
            if back_after.is_none() && (ch.next_difficulty() as f64 / base) < back {
                back_after = Some(ch.clock - left);
            }
            ch.mine(base, solve, Stamp::True);
            if i == 0 {
                worst_first = worst_first.max(ch.clock - left);
            }
        }
        worst_slow = worst_slow.max(back_after.unwrap_or(ch.clock - left));
    }
    let mean_block_secs = (ch.clock - t0) / (2 * HOP_CYCLES * phase_blocks) as f64;
    for _ in 0..phase_blocks {
        ch.mine(high, solve, Stamp::True);
    }
    let left = ch.clock;
    let mut i = 0usize;
    while ch.next_difficulty() as f64 / base >= back {
        ch.mine(base, solve, Stamp::True);
        i += 1;
        if i == 1 {
            worst_first = worst_first.max(ch.clock - left);
        }
        assert!(i < 200_000, "hop never came back");
    }
    Hop {
        drop,
        phase_blocks,
        worst_first_block_secs: worst_first,
        worst_slow_stretch_secs: worst_slow,
        left_for_good_secs: ch.clock - left,
        mean_block_secs,
        refused_stamps: ch.refused_stamps,
    }
}

// ---------------------------------------------------------------- stalls

pub const STALLS_SECS: [u64; 3] = [3_600, 86_400, 7 * 86_400];

#[derive(Debug, Clone)]
pub struct Recovery {
    pub stall_secs: u64,
    pub first_block_secs: f64,
    /// Mean block time over the first window of blocks after the chain resumes (the stall itself is not counted).
    pub mean_block_secs: f64,
    pub shortest_block_secs: f64,
    pub longest_block_secs: f64,
    pub refused_stamps: usize,
}

/// A chain settled at the base stops for `stall_secs` (nobody mines: a Monero stall), then the same hashrate returns with true stamps.
pub fn stall_recovery(stall_secs: u64) -> Recovery {
    stall_recovery_with(Constants::mainnet(), stall_secs)
}

/// [`stall_recovery`] on a copy of the constants.
pub fn stall_recovery_with(c: Constants, stall_secs: u64) -> Recovery {
    let mut ch = settled(c, LAUNCH_HASHRATE, 1);
    ch.clock += stall_secs as f64;
    let t0 = ch.clock;
    let mut prev = t0;
    let (mut first, mut short, mut long) = (0.0f64, f64::INFINITY, 0.0f64);
    for i in 0..c.window {
        ch.mine(LAUNCH_HASHRATE, Solve::Exact, Stamp::True);
        let dt = ch.clock - prev;
        prev = ch.clock;
        if i == 0 {
            first = dt;
        }
        short = short.min(dt);
        long = long.max(dt);
    }
    Recovery {
        stall_secs,
        first_block_secs: first,
        mean_block_secs: (ch.clock - t0) / c.window as f64,
        shortest_block_secs: short,
        longest_block_secs: long,
        refused_stamps: ch.refused_stamps,
    }
}

#[derive(Debug, Clone)]
pub struct CatchUp {
    pub stall_secs: u64,
    /// The returning miner's hashrate as a multiple of the base the chain was settled at.
    pub miner_multiple: u32,
    /// Real seconds from the chain resuming until the back-dating miner's difficulty has caught up with his hashrate.
    pub window_secs: f64,
    pub blocks_backdated: usize,
    /// The same miner, the same stall, TRUE stamps, over the same real window.
    pub blocks_true: usize,
    /// One block per target interval over the same real window.
    pub blocks_schedule: f64,
    /// Of the back-dated chain and the true-stamped control together.
    pub refused_stamps: usize,
}

impl CatchUp {
    /// The blocks back-dating gains over what the same miner makes stamping truthfully.
    pub fn gain_over_true(&self) -> i64 {
        self.blocks_backdated as i64 - self.blocks_true as i64
    }
}

/// F3: after a stall of `stall_secs` a miner of `miner_multiple` x the base back-dates (previous stamp + one target) until a block costs
/// him a whole target interval; the control is the same miner with true stamps over the same real time. Exact solves.
pub fn stall_backdate(stall_secs: u64, miner_multiple: u32) -> CatchUp {
    stall_backdate_with(Constants::mainnet(), stall_secs, miner_multiple)
}

/// [`stall_backdate`] on a copy of the constants.
pub fn stall_backdate_with(c: Constants, stall_secs: u64, miner_multiple: u32) -> CatchUp {
    let h = LAUNCH_HASHRATE * miner_multiple as f64;
    let start = |c: Constants| {
        let mut ch = settled(c, LAUNCH_HASHRATE, 1);
        ch.clock += stall_secs as f64;
        ch
    };
    let mut back = start(c);
    let t0 = back.clock;
    let mut n = 0usize;
    loop {
        back.mine(h, Solve::Exact, Stamp::BackDated);
        n += 1;
        if back.next_difficulty() as f64 / h >= c.target_time as f64 {
            break;
        }
        assert!(n < 400_000, "stall_backdate hit its cap");
    }
    let window = back.clock - t0;
    let mut honest = start(c);
    let mut m = 0usize;
    loop {
        honest.mine(h, Solve::Exact, Stamp::True);
        if honest.clock - t0 > window {
            break;
        }
        m += 1;
    }
    CatchUp {
        stall_secs,
        miner_multiple,
        window_secs: window,
        blocks_backdated: n,
        blocks_true: m,
        blocks_schedule: window / c.target_time as f64,
        refused_stamps: back.refused_stamps + honest.refused_stamps,
    }
}

// ---------------------------------------------------------------- upward ramps

pub const RAMPS: [u32; 3] = [10, 100, 1_000];

#[derive(Debug, Clone)]
pub struct Ramp {
    pub factor: u32,
    /// Blocks mined after the ramp's end until the expected block time is at least half the target again.
    pub blocks_to_catch_up: usize,
    pub ramp_secs: f64,
    /// Blocks beyond one a target interval, from the ramp's start to the catch-up point.
    pub extra_blocks: f64,
    /// The expected block time at the ramp's end, in seconds.
    pub block_secs_at_ramp_end: f64,
    pub refused_stamps: usize,
}

/// The hashrate rises geometrically from the base to `factor` x the base over one window of blocks, then holds. Exact solves, true stamps.
pub fn ramp(factor: u32) -> Ramp {
    ramp_with(Constants::mainnet(), factor)
}

/// [`ramp`] on a copy of the constants.
pub fn ramp_with(c: Constants, factor: u32) -> Ramp {
    let mut ch = settled(c, LAUNCH_HASHRATE, 1);
    let t0 = ch.clock;
    for i in 1..=c.window {
        let h = LAUNCH_HASHRATE * (factor as f64).powf(i as f64 / c.window as f64);
        ch.mine(h, Solve::Exact, Stamp::True);
    }
    let ramp_secs = ch.clock - t0;
    let high = LAUNCH_HASHRATE * factor as f64;
    let at_end = ch.next_difficulty() as f64 / high;
    let mut after = 0usize;
    while (ch.next_difficulty() as f64 / high) < c.target_time as f64 / 2.0 {
        ch.mine(high, Solve::Exact, Stamp::True);
        after += 1;
        assert!(after < 100_000, "ramp never caught up");
    }
    Ramp {
        factor,
        blocks_to_catch_up: after,
        ramp_secs,
        extra_blocks: (c.window + after) as f64 - (ch.clock - t0) / c.target_time as f64,
        block_secs_at_ramp_end: at_end,
        refused_stamps: ch.refused_stamps,
    }
}

// ---------------------------------------------------------------- the launch sweep

pub const LAUNCH_SWEEP: [f64; 7] = [1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9];

#[derive(Debug, Clone)]
pub struct Launch {
    pub hashrate: f64,
    pub blocks_first_hour: usize,
    /// Blocks in the first hour minus one a target interval.
    pub over_schedule_first_hour: f64,
    pub longest_block_secs: f64,
    /// The mean block time of the last window of the run.
    pub last_window_mean_secs: f64,
    pub refused_stamps: usize,
}

/// An honest launch at a constant hashrate: genesis stamped at the launch instant, the floor in force, true stamps, exact solves. Runs for
/// at least an hour of the chain's clock and at least two windows of blocks.
pub fn launch(hashrate: f64) -> Launch {
    launch_with(Constants::mainnet(), hashrate)
}

/// [`launch`] on a copy of the constants.
pub fn launch_with(c: Constants, hashrate: f64) -> Launch {
    let mut ch = Chain::new(c, GENESIS_STAMP, GENESIS_STAMP as f64, 1);
    let t0 = ch.clock;
    let mut prev = t0;
    let mut longest = 0.0f64;
    let mut first_hour = 0usize;
    while ch.clock - t0 <= 3600.0 || ch.blocks.len() < 2 * c.window {
        ch.mine(hashrate, Solve::Exact, Stamp::True);
        longest = longest.max(ch.clock - prev);
        prev = ch.clock;
        if ch.clock - t0 <= 3600.0 {
            first_hour += 1;
        }
    }
    let n = ch.blocks.len();
    Launch {
        hashrate,
        blocks_first_hour: first_hour,
        over_schedule_first_hour: first_hour as f64 - 3600.0 / c.target_time as f64,
        longest_block_secs: longest,
        last_window_mean_secs: (ch.clock - ch.blocks[n - 1 - c.window].real_time) / c.window as f64,
        refused_stamps: ch.refused_stamps,
    }
}

// ---------------------------------------------------------------- stamp-lying minorities (random solves, a long run)

/// Blocks measured in every stamp-lying run, the same length as the DR-9 runs of Story 17.9.
pub const STAMP_RUN_BLOCKS: usize = 200_000;

#[derive(Debug, Clone, Copy)]
pub struct Lying {
    pub mean_block_secs: f64,
    pub refused_stamps: usize,
}

/// The mean block time under a stamp policy: settle, two windows under the policy, then `n` measured blocks (the shape of [`dr9_with`]).
fn mean_under(c: Constants, n: usize, seed: u64, mut one: impl FnMut(&mut Chain)) -> Lying {
    let mut ch = settled(c, 400_000.0, seed);
    for _ in 0..2 * c.window {
        one(&mut ch);
    }
    let t0 = ch.clock;
    for _ in 0..n {
        one(&mut ch);
    }
    Lying { mean_block_secs: (ch.clock - t0) / n as f64, refused_stamps: ch.refused_stamps }
}

/// A minority that wins `share_ppt` per 1000 blocks and stamps its own blocks alternately at the future limit and at median + 1.
pub fn alternating(share_ppt: u32, n: usize, seed: u64) -> Lying {
    alternating_with(Constants::mainnet(), share_ppt, n, seed)
}

/// [`alternating`] on a copy of the constants.
pub fn alternating_with(c: Constants, share_ppt: u32, n: usize, seed: u64) -> Lying {
    let h = 400_000.0;
    let mut at_limit = true;
    mean_under(c, n, seed, |ch| {
        let want = if at_limit { Want::Limit } else { Want::MedianPlusOne };
        if ch.mine_two(h, share_ppt, want, Want::True, Solve::Random).0 {
            at_limit = !at_limit;
        }
    })
}

/// A miner of `share_ppt` per 1000 blocks who stamps the future limit ONLY when the block he just solved took more than `long_gap_secs`
/// since the one before it; every other block (his and the others') is stamped true.
pub fn selective(c: Constants, share_ppt: u32, long_gap_secs: f64, n: usize, seed: u64) -> Lying {
    let h = 400_000.0;
    mean_under(c, n, seed, |ch| {
        ch.mine_two(h, share_ppt, Want::LimitAfter(long_gap_secs), Want::True, Solve::Random);
    })
}

pub const SWEEP_SHARES_PPT: [u32; 5] = [10, 100, 200, 330, 490];
pub const SWEEP_SEEDS: [u64; 5] = [11, 1, 2, 3, 42];
/// The limit the sweep is about (D-833), set on a COPY of the constants.
pub const SWEEP_LIMIT_SECS: u64 = 240;

/// The constants in force with the future-time limit set to [`SWEEP_LIMIT_SECS`] explicitly, on a copy. The node's are never set.
pub fn at_240s() -> Constants {
    let mut c = Constants::mainnet();
    c.future_time_limit = SWEEP_LIMIT_SECS;
    c
}

/// One share of the 240 s sweep, one mean block time per seed of [`SWEEP_SEEDS`].
pub fn sweep_240s(share_ppt: u32) -> [f64; 5] {
    SWEEP_SEEDS.map(|s| dr9_with(at_240s(), share_ppt, STAMP_RUN_BLOCKS, s))
}

// ---------------------------------------------------------------- the selfish miner (ONE chain: see RESULTS.md for what that leaves out)

pub const SELFISH_SHARES_PPT: [u32; 3] = [250, 330, 400];
/// Blocks FOUND (canonical and orphaned) in a measured selfish run.
pub const SELFISH_RUN_FOUND: usize = 400_000;

#[derive(Debug, Clone)]
pub struct Selfish {
    pub alpha_ppt: u32,
    pub gamma_ppt: u32,
    /// The selfish miner's share of the canonical blocks.
    pub revenue_share: f64,
    /// Orphaned blocks / blocks found.
    pub stale_rate: f64,
    /// The selfish miner's canonical blocks per hour of real time.
    pub selfish_blocks_per_hour: f64,
    pub canonical_block_secs: f64,
    pub refused_stamps: usize,
}

/// The Eyal-Sirer state machine. Only CANONICAL blocks enter the real LWMA, stamped with the time they were mined, at the difficulty in
/// force when they become canonical; fork choice is by length. `gamma_ppt`: the share of honest hashrate that mines on the selfish branch
/// in a one-against-one race.
pub fn selfish(alpha_ppt: u32, gamma_ppt: u32, found: usize, seed: u64) -> Selfish {
    selfish_with(Constants::mainnet(), alpha_ppt, gamma_ppt, found, seed)
}

/// [`selfish`] on a copy of the constants. Under a stamp-reading rule the solve is that of a miner stamping the true time on the public tip,
/// and a canonical block's difficulty is read from the stamp it carries when it becomes canonical (an approximation: RESULTS.md).
pub fn selfish_with(c: Constants, alpha_ppt: u32, gamma_ppt: u32, found: usize, seed: u64) -> Selfish {
    let h = LAUNCH_HASHRATE;
    let mut ch = settled(c, h, seed);
    let warm = 20 * c.window;
    let mut private: std::collections::VecDeque<u64> = Default::default(); // stamps (mining times) of the withheld blocks
    let mut race: Option<(u64, u64)> = None; // (the selfish block, the honest block) at one height
    let (mut mine, mut theirs, mut orphans) = (0usize, 0usize, 0usize);
    let mut t0 = ch.clock;
    let canon = |ch: &mut Chain, stamp: u64| {
        let ts = stamp.max(ch.median() + 1).min(ch.limit());
        let d = ch.difficulty_for_stamp(ts);
        ch.publish(d, stamp);
    };
    for i in 0..warm + found {
        if i == warm {
            (mine, theirs, orphans) = (0, 0, 0);
            t0 = ch.clock;
        }
        ch.solve(h, Solve::Random);
        let now = ch.clock.floor() as u64;
        let is_selfish = ch.draw_share(alpha_ppt);
        if let Some((s, o)) = race.take() {
            if is_selfish {
                canon(&mut ch, s);
                canon(&mut ch, now);
                mine += 2;
            } else if ch.draw_share(gamma_ppt) {
                canon(&mut ch, s);
                canon(&mut ch, now);
                mine += 1;
                theirs += 1;
            } else {
                canon(&mut ch, o);
                canon(&mut ch, now);
                theirs += 2;
            }
            orphans += 1;
        } else if is_selfish {
            private.push_back(now);
        } else {
            match private.len() {
                0 => {
                    canon(&mut ch, now);
                    theirs += 1;
                }
                1 => race = Some((private.pop_front().expect("one"), now)),
                2 => {
                    while let Some(s) = private.pop_front() {
                        canon(&mut ch, s);
                        mine += 1;
                    }
                    orphans += 1;
                }
                _ => {
                    let s = private.pop_front().expect("more than two");
                    canon(&mut ch, s);
                    mine += 1;
                    orphans += 1;
                }
            }
        }
    }
    let elapsed = ch.clock - t0;
    Selfish {
        alpha_ppt,
        gamma_ppt,
        revenue_share: mine as f64 / (mine + theirs) as f64,
        stale_rate: orphans as f64 / found as f64,
        selfish_blocks_per_hour: mine as f64 / (elapsed / 3600.0),
        canonical_block_secs: elapsed / (mine + theirs) as f64,
        refused_stamps: ch.refused_stamps,
    }
}
