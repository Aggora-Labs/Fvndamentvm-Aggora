//! Story 19.20 (D-834): the cost of attacking AGC by merge mining, computed. `[RESEARCH-GRADE]` `[CANDIDATE]` `[SIMULATION]`; nothing here clears I-9.
//!
//! Four parts: (1) a selfish miner on a TWO-BRANCH model (a public and a private branch, fork choice by summed work), with gamma a parameter;
//! (2) a pool's marginal cost to mine or attack AGC, against total Monero hashrate; (3) the cost in hashes and in rented hashpower to rewrite a
//! day, a week and a month; (4) the cost of a split past the rewind cap. The block target, the floor, the epoch and the rewind cap are READ
//! from the node and the reference model (the floor is the node's constant, D-816), never retyped. Every Monero or market figure is an [`Inputs`] field with a date and a source, or is
//! marked ASSUMED. A model is not evidence of safety: no real pool was measured and gamma is assumed.

use crate::{reward_agc_per_block, Constants, Rng};

/// The deepest reorg a node follows (`MAX_REWIND_DEPTH`, `docs/mechanisms.md` section 2), read from the node.
pub const MAX_REWIND_DEPTH: u64 = tari_core::chain_storage::agc_state::MAX_REWIND_DEPTH;
/// An epoch in blocks (`EPOCH_BLOCKS`, section 2), read from the reference model.
pub const EPOCH_BLOCKS: u64 = phase1_math::BLOCKS_PER_EPOCH;
/// Monero's block target in seconds: `DIFFICULTY_TARGET_V2` (`docs/security/launch-security.md` section A.2), the one Monero constant the model needs.
pub const MONERO_TARGET_SECS: u64 = 120;

/// Every outside figure, each sourced or marked ASSUMED. Change one here and every table moves.
#[derive(Debug, Clone, Copy)]
pub struct Inputs {
    /// SOURCED: `difficulty` of Monero block 3,822,000 (hash 3dab161e...589b6f), read 2026-12-06 from a public monerod (`xmr-node.cakewallet.com:18081`,
    /// `get_block_header_by_height`); the header is `tests/fixtures/monero_header_3822000.json`. Hashrate = difficulty / 120 s.
    pub monero_difficulty: u64,
    /// SOURCED: that header's `reward`, in piconero (0.60003072 XMR: the tail emission 0.6 XMR plus a fee).
    pub xmr_reward_piconero: u64,
    /// ASSUMED (no price source was reachable; nothing in the project defines it): USD per XMR. Sensitivity: every USD figure scales with it.
    pub xmr_price_usd: f64,
    /// ASSUMED: the USD price of a hash is this multiple of the Monero mining revenue the hash would earn (its OPPORTUNITY COST). 1.0 is the
    /// break-even price of rented hashpower. It is neither a floor nor a ceiling: an owner of hardware pays only electricity (less), a market may
    /// charge more, and a merge-miner's marginal hash cost for AGC is about zero (part 2). A winning branch also earns its own block rewards.
    pub rental_multiple: f64,
}

impl Inputs {
    pub fn dated_2026_12_06() -> Self {
        Self { monero_difficulty: 674_683_564_831, xmr_reward_piconero: 600_030_720_000, xmr_price_usd: 150.0, rental_multiple: 1.0 }
    }
    /// Monero's hashrate in H/s: difficulty / target.
    pub fn monero_hashrate(&self) -> f64 {
        self.monero_difficulty as f64 / MONERO_TARGET_SECS as f64
    }
    /// USD per hash at the opportunity-cost price (not a floor, not a ceiling): a Monero block's reward value over the expected hashes to find one (its difficulty).
    pub fn usd_per_hash(&self) -> f64 {
        self.xmr_reward_piconero as f64 / 1e12 * self.xmr_price_usd * self.rental_multiple / self.monero_difficulty as f64
    }
}

// ------------------------------------------------------------------------------------------------ part 1: the two-branch selfish miner

#[derive(Clone, Copy, PartialEq, Debug)]
enum Owner {
    Selfish,
    Honest,
}

/// One branch above the fork point: its blocks and its summed work. Fork choice compares `work`, as the node does (most accumulated difficulty).
#[derive(Default, Clone)]
struct Branch {
    blocks: Vec<Owner>,
    work: f64,
}
impl Branch {
    fn push(&mut self, o: Owner, d: f64) {
        self.blocks.push(o);
        self.work += d;
    }
    fn clear(&mut self) {
        self.blocks.clear();
        self.work = 0.0;
    }
    fn count(&self, o: Owner) -> usize {
        self.blocks.iter().filter(|b| **b == o).count()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TwoBranch {
    pub alpha: f64,
    pub gamma: f64,
    pub found: usize,
    pub selfish_canonical: usize,
    pub honest_canonical: usize,
    pub selfish_orphaned: usize,
    pub honest_orphaned: usize,
}

impl TwoBranch {
    /// The selfish miner's share of the canonical blocks.
    pub fn share(&self) -> f64 {
        let all = self.selfish_canonical + self.honest_canonical;
        if all == 0 {
            return 0.0;
        }
        self.selfish_canonical as f64 / all as f64
    }
    /// Orphaned blocks over blocks found: the stale rate the strategy causes.
    pub fn stale_rate(&self) -> f64 {
        if self.found == 0 {
            return 0.0;
        }
        (self.selfish_orphaned + self.honest_orphaned) as f64 / self.found as f64
    }
    /// The selfish miner's canonical blocks per block it and the honest miners FIND (difficulty held fixed: the LWMA's later correction, which
    /// raises canonical blocks per hour back toward the target, is measured on the one-chain lab, `strategies::selfish`, S9).
    pub fn selfish_canonical_per_found(&self) -> f64 {
        if self.found == 0 {
            return 0.0;
        }
        self.selfish_canonical as f64 / self.found as f64
    }
}

/// The Eyal-Sirer strategy on two explicit branches, `found` blocks found in all, a fixed per-block difficulty `d` on both branches.
/// `gamma`: the share of honest miners that mines on the selfish branch when both branches have the same work (a tie). With `selfish = false`
/// the pool publishes at once (the honest baseline: the negative control of the tests).
pub fn two_branch(alpha: f64, gamma: f64, found: usize, seed: u64, selfish: bool) -> TwoBranch {
    let d = 1.0;
    let mut rng = Rng(seed);
    let (mut public, mut private) = (Branch::default(), Branch::default());
    let mut tie = false;
    let mut r = TwoBranch { alpha, gamma, found, selfish_canonical: 0, honest_canonical: 0, selfish_orphaned: 0, honest_orphaned: 0 };
    for _ in 0..found {
        let pool_found = rng.unit() < alpha;
        if tie {
            // both branches carry one block and the network sees both
            if pool_found && selfish {
                private.push(Owner::Selfish, d);
                r.selfish_canonical += private.count(Owner::Selfish);
                r.honest_orphaned += public.count(Owner::Honest);
            } else if !pool_found && rng.unit() < gamma {
                // an honest block on the selfish branch: that branch is two heavy, the honest branch's block is orphaned
                r.selfish_canonical += private.count(Owner::Selfish);
                r.honest_canonical += 1;
                r.honest_orphaned += public.count(Owner::Honest);
            } else {
                // an honest block (or, for the baseline, the pool's) on the honest branch: the selfish block is orphaned
                if pool_found {
                    r.selfish_canonical += 1;
                } else {
                    r.honest_canonical += 1;
                }
                r.honest_canonical += public.count(Owner::Honest);
                r.selfish_orphaned += private.count(Owner::Selfish);
            }
            public.clear();
            private.clear();
            tie = false;
        } else if pool_found {
            if selfish {
                private.push(Owner::Selfish, d);
            } else {
                r.selfish_canonical += 1;
            }
        } else {
            public.push(Owner::Honest, d);
            let lead_before = private.work - (public.work - d);
            if private.blocks.is_empty() {
                r.honest_canonical += 1;
                public.clear();
            } else if lead_before == d {
                tie = true; // publish the one private block: both branches have equal work
            } else if lead_before == 2.0 * d {
                r.selfish_canonical += private.blocks.len();
                r.honest_orphaned += public.blocks.len();
                private.clear();
                public.clear();
            } else {
                // a lead of three or more: publish one block, which wins; the honest block is orphaned
                private.blocks.remove(0);
                private.work -= d;
                r.selfish_canonical += 1;
                r.honest_orphaned += public.blocks.len();
                public.clear();
            }
        }
    }
    r
}

/// Eyal and Sirer (2013), eq. 8: the selfish pool's relative revenue. The independent check of [`two_branch`].
pub fn eyal_sirer_revenue(alpha: f64, gamma: f64) -> f64 {
    let a = alpha;
    (a * (1.0 - a).powi(2) * (4.0 * a + gamma * (1.0 - 2.0 * a)) - a.powi(3)) / (1.0 - a * (1.0 + (2.0 - a) * a))
}

// ------------------------------------------------------------------------------------------------ part 2: a pool against total Monero

/// A pool with `pool_monero_share` of Monero's hashrate, merge-mining AGC where `participation` of Monero's hashrate does. Returns the pool's
/// share of AGC's hashrate (an error when the pool's share exceeds the participation: it cannot hold more of Monero than merge-mines). The pool's marginal hashes for AGC are ZERO: the hash that solves the Monero block is the hash that solves AGC's
/// (D-28); what merge-mining adds is a tag in the coinbase and a second node to run, neither modelled.
pub fn pool_agc_share(pool_monero_share: f64, participation: f64) -> Result<f64, String> {
    if !(participation > 0.0 && participation <= 1.0) {
        return Err(format!("participation {participation} is outside (0, 1]"));
    }
    if !(pool_monero_share >= 0.0) || pool_monero_share > participation {
        return Err(format!("a pool's share of Monero ({pool_monero_share}) cannot exceed the participating share ({participation}): the pool is not merge-mining all of it"));
    }
    Ok(pool_monero_share / participation)
}

/// AGC's own difficulty (expected hashes a block) when `participation` of Monero's hashrate mines it at the target.
pub fn agc_difficulty(inp: &Inputs, c: &Constants, participation: f64) -> f64 {
    (inp.monero_hashrate() * participation * c.target_time as f64).max(c.min_difficulty as f64)
}

/// AGC a day, with `alpha` of AGC's hashrate: honestly; selfishly while difficulty is still held (the first retarget window after the
/// strategy starts: [`TwoBranch::selfish_canonical_per_found`]); and selfishly once the LWMA has retargeted, when canonical blocks return to
/// the target rate and the pool earns its canonical SHARE of all of them. The first gap is the marginal cost of starting the attack, paid
/// while the difficulty catches up; the last is what it earns for ever after (a negative gap is a profit).
pub fn selfish_daily_agc(t: &TwoBranch, c: &Constants) -> (f64, f64, f64) {
    assert!(c.target_time > 0, "a zero block target");
    let blocks_a_day = 86_400.0 / c.target_time as f64;
    let r = reward_agc_per_block();
    (t.alpha * blocks_a_day * r, t.selfish_canonical_per_found() * blocks_a_day * r, t.share() * blocks_a_day * r)
}

// ------------------------------------------------------------------------------------------------ parts 3 and 4: rewriting history

#[derive(Debug, Clone, Copy)]
pub struct Rewrite {
    /// `n`: the blocks the honest chain has above the fork point WHEN THE ATTACKER STARTS (the history to rewrite).
    pub blocks: u64,
    pub difficulty: f64,
    pub ratio: f64,
    /// The reorg depth AT OVERTAKING: the honest blocks the new branch replaces, `n * r / (r - 1)`, since the honest chain keeps growing. This is the
    /// depth a node's rewind cap judges. Infinite for `r <= 1`.
    pub reorg_depth: f64,
    /// Expected hashes: the attacker mines `reorg_depth` blocks of difficulty `D`, so `reorg_depth * D`, whatever `r` is once `reorg_depth` is fixed.
    pub hashes: f64,
    pub hours: f64,
    /// Whether `reorg_depth` is within `MAX_REWIND_DEPTH`: only then does a node that is already synced follow the branch. Beyond it, synced nodes
    /// refuse it whatever the work (a split); only a node that accepts a deep branch (a fresh sync, or before checkpoints) is rewritten.
    pub within_cap: bool,
    /// Probability of ever catching up when `r < 1` (Nakamoto: `r^n`); 1 for `r > 1`.
    pub success_probability: f64,
}

/// Rewriting a history that is `n` blocks deep when the attacker starts, at per-block difficulty `d` and honest hashrate `h = d / target`, with an
/// attacker of `ratio` times `h`. The honest chain keeps growing while the attacker works: it makes up `n` blocks at a net `(r - 1)` blocks per target
/// interval, so the reorg is `n * r / (r - 1)` blocks deep at overtaking and costs that many blocks of work. Panics on `target == 0`; `n == 0` costs nothing.
pub fn rewrite(n: u64, d: f64, target: u64, ratio: f64) -> Rewrite {
    assert!(target > 0, "a zero block target");
    assert!(ratio > 0.0, "a non-positive hashrate ratio");
    let t = target as f64;
    if n == 0 {
        return Rewrite { blocks: 0, difficulty: d, ratio, reorg_depth: 0.0, hashes: 0.0, hours: 0.0, within_cap: true, success_probability: 1.0 };
    }
    if ratio > 1.0 {
        let secs = n as f64 * t / (ratio - 1.0);
        let depth = n as f64 * ratio / (ratio - 1.0);
        Rewrite { blocks: n, difficulty: d, ratio, reorg_depth: depth, hashes: depth * d, hours: secs / 3600.0, within_cap: depth <= MAX_REWIND_DEPTH as f64, success_probability: 1.0 }
    } else {
        Rewrite { blocks: n, difficulty: d, ratio, reorg_depth: f64::INFINITY, hashes: f64::INFINITY, hours: f64::INFINITY, within_cap: false, success_probability: ratio.powf(n as f64) }
    }
}

/// A day, a week and a month at the target, in blocks of history at the start: `86400 / target`, and a month is one epoch.
pub fn history_spans(c: &Constants) -> [(&'static str, u64); 3] {
    assert!(c.target_time > 0);
    let day = 86_400 / c.target_time;
    [("a day", day), ("a week", 7 * day), ("a month (one epoch)", EPOCH_BLOCKS)]
}

/// The cost of a split past the rewind cap: a reorg exactly `MAX_REWIND_DEPTH + 1` deep at overtaking, which no node already on the honest chain
/// follows, so the network divides until a person resyncs the nodes on the losing side. The hashes are `(cap + 1) * D`; the fork depth at the start
/// is `(cap + 1) * (r - 1) / r`, and the time `(cap + 1) * target / r`.
pub fn split_past_rewind_cap(d: f64, target: u64, ratio: f64) -> Rewrite {
    let depth = MAX_REWIND_DEPTH + 1;
    if ratio > 1.0 {
        let n = (depth as f64 * (ratio - 1.0) / ratio).ceil() as u64;
        let mut w = rewrite(n, d, target, ratio);
        w.reorg_depth = depth as f64;
        w.hashes = depth as f64 * d;
        w.hours = depth as f64 * target as f64 / ratio / 3600.0;
        w.within_cap = false;
        w
    } else {
        rewrite(depth, d, target, ratio)
    }
}
