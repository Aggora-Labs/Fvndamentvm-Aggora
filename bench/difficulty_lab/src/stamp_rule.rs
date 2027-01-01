//! How far below its parents a stamp may be: a search for the best stamp play of a majority under each candidate rule. `[CANDIDATE]`
//! `[SIMULATION]`; an idealised miner, and nothing here clears I-9.
//!
//! [`Chain`] is a fast copy of the node's integer difficulty rule, because a search tries thousands of chains a second. It is a copy, so
//! `tests/stamp_rule.rs` holds it to the node's own LWMA, rise cap and median at every height of every kind of play.

/// Seconds a block should take, blocks in the window, the solve-time cap, the future-time limit, the median count, MainNet's least target.
pub const T: u64 = 60;
pub const N: usize = 90;
pub const SOLVE_CAP: u64 = 360;
pub const FTL: u64 = 240;
pub const MEDIAN: usize = 11;
pub const FLOOR: u64 = 600_000;
pub const START: u64 = 1_000_000_000;

/// The candidate rules. Every one keeps the median rule and the future-time limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// Today: above the median of the last 11, nothing more.
    Today,
    /// At most `X` s below the parent's stamp.
    Parent(u64),
    /// At most `X` s below the highest of the last 11 stamps (the stamps the median already reads).
    High11(u64),
    /// At most `X` s below the highest stamp of the whole chain.
    HighAll(u64),
    /// No new limit on a stamp: the difficulty measures its window from the highest stamp of the chain up to the window's first block.
    Measure,
}

#[derive(Clone)]
pub struct Chain {
    pub s: Vec<u64>,
    pub d: Vec<u64>,
    /// The highest stamp of the chain up to each block.
    pub top: Vec<u64>,
    pub clock: f64,
    pub rule: Rule,
    /// The rise cap in permille (1010 in the node). A field so that one table can show what the cap itself costs.
    pub rise: u128,
}

impl Chain {
    /// A chain that has run at `rate` H/s with true stamps for a window and more.
    pub fn settled(rate: f64, rule: Rule) -> Self {
        let n = N as u64 + 20;
        let d = ((rate * T as f64) as u64).max(FLOOR);
        let s: Vec<u64> = (0..n).map(|i| START - (n - 1 - i) * T).collect();
        Chain { top: s.clone(), d: vec![d; n as usize], s, clock: START as f64, rule, rise: 1010 }
    }
    pub fn next_target(&self) -> u64 {
        let l = self.s.len();
        let n = N.min(l - 1);
        let f = l - 1 - n;
        let (mut sum, mut wt) = (0u128, 0u64);
        let mut prev = if self.rule == Rule::Measure { self.top[f] } else { self.s[f] };
        for i in 1..=n {
            sum += self.d[f + i] as u128;
            let t = if self.s[f + i] > prev { self.s[f + i] } else { prev + 1 };
            wt += (t - prev).min(SOLVE_CAP) * i as u64;
            prev = t;
        }
        let k = (n * (n + 1)) as u128 * T as u128 / 2;
        let lwma = (sum / n as u128) * k / wt as u128;
        let p = self.d[l - 1] as u128;
        lwma.min((p * self.rise / 1000).max(p + 1)).max(FLOOR as u128).min(u64::MAX as u128) as u64
    }
    pub fn median(&self) -> u64 {
        let l = self.s.len();
        let mut v = [0u64; MEDIAN];
        v.copy_from_slice(&self.s[l - MEDIAN..]);
        v.sort_unstable();
        v[MEDIAN / 2]
    }
    /// The lowest stamp the next block may carry.
    pub fn low(&self) -> u64 {
        let l = self.s.len();
        let m = self.median() + 1;
        match self.rule {
            Rule::Today | Rule::Measure => m,
            Rule::Parent(x) => m.max(self.s[l - 1] - x),
            Rule::High11(x) => m.max(self.s[l - MEDIAN..].iter().max().unwrap() - x),
            Rule::HighAll(x) => m.max(self.top[l - 1] - x),
        }
    }
    pub fn limit(&self) -> u64 {
        self.clock as u64 + FTL
    }
    pub fn push(&mut self, stamp: u64, d: u64) {
        debug_assert!(stamp >= self.low() && (stamp <= self.limit() || stamp == self.low()));
        self.top.push(stamp.max(*self.top.last().unwrap()));
        self.s.push(stamp);
        self.d.push(d);
    }
}

/// What a play does with one block. Every stamp is made legal before it is used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// The lowest legal stamp.
    Low,
    /// The true clock.
    True,
    /// The highest legal stamp.
    Limit,
    /// The parent's stamp plus so many seconds (may be negative).
    Step(i64),
    /// The highest stamp of the last window plus so many seconds (may be negative).
    Over(i64),
    /// A ramp: the last stamp THIS ACT wrote, plus so many seconds; from the lowest legal stamp again when it would pass the limit.
    Ramp(i64),
}

/// When a part of a play ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    Blocks(u32),
    /// The clock is at least so far past the highest stamp of the window.
    LagAtLeast(u32),
    /// The clock is at most so far past the highest stamp of the window.
    LagAtMost(u32),
}

/// A play: an opening, then a cycle of parts. `mix` of every 11 blocks follow the part's first act, the others its second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub a: Act,
    pub b: Act,
    pub mix: u8,
    pub end: End,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Play {
    pub opening: Part,
    pub cycle: Vec<Part>,
}

pub struct Player<'a> {
    play: &'a Play,
    at: usize,
    done: u32,
    n: u64,
    ramp: u64,
}
impl<'a> Player<'a> {
    pub fn new(play: &'a Play) -> Self {
        Player { play, at: 0, done: 0, n: 0, ramp: 0 }
    }
    /// The stamp of this play's next block on `c`, at the chain's clock. Always legal.
    pub fn stamp(&mut self, c: &Chain) -> u64 {
        let l = c.s.len();
        let high = *c.s[l - 91.min(l)..].iter().max().unwrap();
        let lag = (c.clock as u64).saturating_sub(high);
        for _ in 0..self.play.cycle.len() + 1 {
            let p = self.part();
            let over = match p.end {
                End::Blocks(k) => self.done >= k,
                End::LagAtLeast(v) => self.done >= 1 && lag >= v as u64 || self.done > 3000,
                End::LagAtMost(v) => self.done >= 1 && lag <= v as u64,
            };
            if !over {
                break;
            }
            self.at += 1;
            self.done = 0;
        }
        let p = self.part();
        let act = if (self.n % 11) < p.mix as u64 { p.a } else { p.b };
        self.n += 1;
        self.done += 1;
        let (lo, hi) = (c.low(), c.limit());
        let parent = c.s[l - 1];
        let want = match act {
            Act::Low => lo,
            Act::True => c.clock as u64,
            Act::Limit => hi,
            Act::Step(k) => parent.saturating_add_signed(k),
            Act::Over(k) => high.saturating_add_signed(k),
            Act::Ramp(k) => {
                let mut r = self.ramp.max(lo).saturating_add_signed(k);
                if r > hi {
                    r = lo.saturating_add_signed(k);
                }
                self.ramp = r.min(hi);
                r
            },
        };
        want.min(hi).max(lo)
    }
    fn part(&self) -> Part {
        if self.at == 0 {
            self.play.opening
        } else {
            self.play.cycle[(self.at - 1) % self.play.cycle.len()]
        }
    }
}

/// A small generator (splitmix64), so a run repeats from its seed.
#[derive(Clone)]
pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    pub fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub fn exp(&mut self) -> f64 {
        -(1.0 - self.f()).ln()
    }
}

/// The mean block time of `play` over `blocks` blocks from a settled chain at `rate` H/s in all, made alone by a miner with `share` of it.
/// EVERY second from the first block on is counted, so a play cannot store time before the measurement. `rng`: random solve times.
pub fn mean_block_time(play: &Play, rule: Rule, rate: f64, share: f64, blocks: u32, rng: Option<&mut Rng>) -> f64 {
    alone(play, Chain::settled(rate, rule), rate * share, blocks, rng)
}
/// The same from a given chain, made by `power` H/s.
pub fn alone(play: &Play, mut c: Chain, power: f64, blocks: u32, mut rng: Option<&mut Rng>) -> f64 {
    let mut p = Player::new(play);
    let t0 = c.clock;
    for _ in 0..blocks {
        let d = c.next_target();
        let e = rng.as_mut().map_or(1.0, |r| r.exp());
        c.clock += e * d as f64 / power;
        let s = p.stamp(&c);
        c.push(s, d);
    }
    (c.clock - t0) / blocks as f64
}

fn act(r: &mut Rng) -> Act {
    const K: [i64; 14] = [0, 1, 30, 60, 120, 180, 240, 300, 359, 360, 361, 480, 720, 1440];
    let k = |r: &mut Rng| {
        if r.below(3) == 0 { r.below(800) as i64 - 300 } else { K[r.below(14) as usize] * if r.below(4) == 0 { -1 } else { 1 } }
    };
    match r.below(9) {
        0 | 1 => Act::Low,
        2 => Act::True,
        3 => Act::Limit,
        4 => Act::Step(k(r)),
        5 | 6 => Act::Over(k(r)),
        _ => Act::Ramp(k(r)),
    }
}
fn end(r: &mut Rng) -> End {
    let size = |r: &mut Rng, m: f64| (m.powf(r.f())) as u32;
    match r.below(5) {
        0..=2 => End::Blocks(size(r, 600.0)),
        3 => End::LagAtLeast(size(r, 60_000.0)),
        _ => End::LagAtMost(size(r, 5_000.0)),
    }
}
fn part(r: &mut Rng) -> Part {
    Part { a: act(r), b: act(r), mix: r.below(12) as u8, end: end(r) }
}
pub fn random_play(r: &mut Rng) -> Play {
    Play { opening: part(r), cycle: (0..1 + r.below(6)).map(|_| part(r)).collect() }
}
pub fn mutate(p: &Play, r: &mut Rng) -> Play {
    let mut q = p.clone();
    for _ in 0..1 + r.below(3) {
        let i = r.below(q.cycle.len() as u64 + 1) as usize;
        let n = q.cycle.len();
        if r.below(10) == 0 && n < 10 {
            q.cycle.insert(i, part(r));
            continue;
        }
        if r.below(10) == 0 && n > 1 && i < n {
            q.cycle.remove(i);
            continue;
        }
        let e = if i == n { &mut q.opening } else { &mut q.cycle[i] };
        match r.below(6) {
            0 => e.a = act(r),
            1 => e.b = act(r),
            2 => e.mix = r.below(12) as u8,
            3 => e.end = end(r),
            4 => {
                let f = 0.7 + 0.6 * r.f();
                let g = |v: u32| ((v as f64 * f).round() as u32).max(1);
                e.end = match e.end {
                    End::Blocks(v) => End::Blocks(g(v)),
                    End::LagAtLeast(v) => End::LagAtLeast(g(v)),
                    End::LagAtMost(v) => End::LagAtMost(g(v)),
                }
            },
            _ => {
                let k = r.below(61) as i64 - 30;
                let x = if r.below(2) == 0 { &mut e.a } else { &mut e.b };
                *x = match *x {
                    Act::Step(v) => Act::Step(v + k),
                    Act::Over(v) => Act::Over(v + k),
                    Act::Ramp(v) => Act::Ramp(v + k),
                    o => o,
                }
            },
        }
    }
    q
}

/// The attacker's read of 2027-01-01: 6 of 11 at the lowest stamp, 5 at the clock for about 5 hours, then 5 on a ramp of 360 s.
pub fn known_warp() -> Play {
    Play {
        opening: Part { a: Act::Low, b: Act::True, mix: 6, end: End::Blocks(250) },
        cycle: vec![Part { a: Act::Low, b: Act::Ramp(360), mix: 6, end: End::Blocks(1000) }],
    }
}

/// The play that is left under every stamp rule: hold the stamps down until the clock is `lag` s ahead, then climb 360 s a block to the clock.
pub fn hold_then_ramp(lag: u32) -> Play {
    let p = |a, end| Part { a, b: a, mix: 11, end };
    Play { opening: p(Act::Limit, End::Blocks(1)), cycle: vec![p(Act::Low, End::LagAtLeast(lag)), p(Act::Over(360), End::LagAtMost(5))] }
}

/// Annealing with restarts over plays; `score` is minimised. Returns the best play, its score and the number of plays tried.
pub fn search(score: &dyn Fn(&Play) -> f64, seeds: &[Play], secs: f64, seed: u64) -> (Play, f64, u64) {
    let t0 = std::time::Instant::now();
    let mut r = Rng(seed);
    let mut best = (seeds[0].clone(), score(&seeds[0]));
    let mut tried = 1;
    let rounds = 6;
    for round in 0..rounds {
        // a round starts from the best of 200 random plays, or (every third round) from a given play or the best so far
        let mut cur = if round % 3 == 2 { best.clone() } else { let p = seeds[round % seeds.len()].clone(); let s = score(&p); (p, s) };
        for _ in 0..200 {
            let p = random_play(&mut r);
            let s = score(&p);
            tried += 1;
            if s < cur.1 { cur = (p, s); }
        }
        let stop = secs * (round + 1) as f64 / rounds as f64;
        let begin = t0.elapsed().as_secs_f64();
        loop {
            let now = t0.elapsed().as_secs_f64();
            if now >= stop { break; }
            let heat = 0.02 * (1.0 - (now - begin) / (stop - begin)).max(0.0);
            let p = mutate(&cur.0, &mut r);
            let s = score(&p);
            tried += 1;
            if s < cur.1 || r.f() < ((cur.1 - s) / (cur.1 * heat.max(1e-9))).exp() {
                cur = (p, s);
                if cur.1 < best.1 { best = cur.clone(); }
            }
        }
    }
    (best.0, best.1, tried)
}

/// True stamps, always: an honest miner.
pub fn honest() -> Play {
    let p = Part { a: Act::True, b: Act::True, mix: 11, end: End::Blocks(1) };
    Play { opening: p, cycle: vec![p] }
}
/// The lowest legal stamp, always (DW-1912).
pub fn always_low() -> Play {
    let p = Part { a: Act::Low, b: Act::Low, mix: 11, end: End::Blocks(1) };
    Play { opening: p, cycle: vec![p] }
}

/// One public chain for `blocks` blocks: a miner with `share` of `rate` follows `play`, the others stamp the true clock (raised to the
/// lowest legal stamp when it is under it). Returns the chain and the seconds it took.
pub fn mixed(play: &Play, rule: Rule, rate: f64, share: f64, blocks: u32, r: &mut Rng) -> (Chain, f64) {
    let mut c = Chain::settled(rate, rule);
    let mut p = Player::new(play);
    let t0 = c.clock;
    for _ in 0..blocks {
        let d = c.next_target();
        c.clock += r.exp() * d as f64 / rate;
        let s = if r.f() < share { p.stamp(&c) } else { (c.clock as u64).max(c.low()) };
        c.push(s, d);
    }
    let t = c.clock - t0;
    (c, t)
}
