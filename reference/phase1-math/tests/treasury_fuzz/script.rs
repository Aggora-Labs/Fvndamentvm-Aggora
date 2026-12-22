// Story 17.7 / 17.8: the SCRIPT of the treasury fuzzer, shared. `treasury_fuzz.rs` (the model) declares this as a module; the node's
// `agc_state/tests/story_17_8.rs` includes the same file by `#[path]`, so one generator and one seed corpus drive both. Pure std: it names no model
// type and no node type, so it compiles in both crates. Nothing here is a rule.
#![allow(dead_code)]

// ───────────────────────────── the world's own constants (the test's, NOT the model's) ─────────────────────────────
pub const BLOCKS_PER_EPOCH_H: u64 = 10;
pub const TERM_EPOCHS_H: u64 = 30;
pub const BLOCKS: usize = (BLOCKS_PER_EPOCH_H * TERM_EPOCHS_H) as usize;
pub const E0: u32 = 3;
pub const CITIES: u8 = 3;
/// The city whose key the thief holds (and the rightful owner holds too).
pub const STOLEN: u32 = 2;
/// Blocks a first release waits behind its sync (`check_release`'s `depth`; the node's is `MAX_REWIND_DEPTH`). Reorgs rewind at most 4.
pub const DEPTH: u64 = 6;
pub const MAX_REORG: u8 = 4;
pub const THIEF: u8 = 0xEE;

pub const SCHEDULES: [&[u16]; 3] = [&[10_000], &[5000, 10_000], &[3333, 6666, 10_000]];

// ───────────────────────────── the script ─────────────────────────────
#[derive(Clone, Debug)]
pub enum Ev {
    /// An honest city approves an award for a worker. `reuse`: the city re-approves an earlier award's (code, K1, schedule) under a new expiry
    /// (the MAY of `mechanisms.md` that DR-1 turns on). `squat`: the thief registers this C on its own city first (DR-5).
    Approve { city: u8, worker: u8, pct: u8, sched: u8, delta: u8, reuse: Option<u16>, squat: bool },
    /// The thief registers an award of its own, `pct` percent of the city's remaining epoch cap.
    ThiefAward { pct: u8 },
    /// The thief registers an award for exactly the cap that is left (DR-4).
    ThiefFill,
    /// The first sync. `stranger`: the thief, with a `k1` it read from a first release.
    Sync { sel: u16, stranger: bool },
    Release { sel: u16 },
    /// The rightful holder cancels a live award (the newest thief-made one when `newest_thief`).
    Cancel { sel: u16, newest_thief: bool },
    Credit { city: u8, agc: u16 },
    /// The Foundation re-keys a city. `skip`: 0 the next revision, 1 the latest again, 2 latest + 2, 3 revision 0.
    Rekey { city: u8, skip: u8 },
    Seal { rev: u8 },
}
impl Ev {
    pub fn rank(&self) -> u8 {
        match self {
            Ev::Approve { .. } | Ev::ThiefAward { .. } | Ev::ThiefFill => 0,
            Ev::Sync { .. } | Ev::Release { .. } => 1,
            Ev::Cancel { .. } => 2,
            _ => 3,
        }
    }
}
#[derive(Clone, Debug, Default)]
pub struct Block {
    pub evs: Vec<Ev>,
    /// A reorg after this block: rewind this many blocks, replay them (and try a fork). 0: none.
    pub reorg: u8,
}
#[derive(Clone, Debug)]
pub struct Script {
    pub blocks: Vec<Block>,
}

pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545F4914F6CDD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}

pub fn gen_script(seed: u64) -> Script {
    let mut r = Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1);
    for _ in 0..4 {
        r.next();
    }
    let mut blocks = Vec::with_capacity(BLOCKS);
    for _ in 0..BLOCKS {
        let n = match r.below(100) {
            0..=29 => 0,
            30..=64 => 1,
            65..=89 => 2,
            _ => 3,
        };
        let evs = (0..n).map(|_| gen_event(&mut r)).collect();
        let reorg = if r.chance(2) { 1 + r.below(MAX_REORG as u64) as u8 } else { 0 };
        blocks.push(Block { evs, reorg });
    }
    Script { blocks }
}

pub fn gen_event(r: &mut Rng) -> Ev {
    match r.below(100) {
        0..=23 => Ev::Approve {
            city: r.below(CITIES as u64) as u8,
            worker: r.below(2) as u8,
            pct: 1 + r.below(100) as u8,
            sched: r.below(3) as u8,
            delta: r.below(7) as u8,
            reuse: if r.chance(40) { Some(r.below(1 << 16) as u16) } else { None },
            squat: r.chance(20),
        },
        24..=27 => Ev::ThiefAward { pct: 1 + r.below(30) as u8 },
        28..=33 => Ev::ThiefFill,
        34..=49 => Ev::Sync { sel: r.below(1 << 16) as u16, stranger: r.chance(35) },
        50..=67 => Ev::Release { sel: r.below(1 << 16) as u16 },
        68..=77 => Ev::Cancel { sel: r.below(1 << 16) as u16, newest_thief: r.chance(60) },
        78..=85 => Ev::Credit { city: r.below(CITIES as u64) as u8, agc: 1 + r.below(500) as u16 },
        86..=92 => Ev::Rekey { city: r.below(CITIES as u64) as u8, skip: if r.chance(70) { 0 } else { 1 + r.below(3) as u8 } },
        _ => Ev::Seal { rev: r.below(12) as u8 },
    }
}


pub fn flatten(s: &Script) -> Vec<(usize, Ev)> {
    s.blocks.iter().enumerate().flat_map(|(i, b)| b.evs.iter().cloned().map(move |e| (i, e))).collect()
}
pub fn rebuild(len: usize, reorgs: &[u8], flat: &[(usize, Ev)]) -> Script {
    let mut blocks: Vec<Block> = (0..len).map(|i| Block { evs: vec![], reorg: reorgs[i] }).collect();
    for (i, e) in flat {
        blocks[*i].evs.push(e.clone());
    }
    Script { blocks }
}

pub fn describe(s: &Script) -> String {
    let mut out = String::new();
    for (i, b) in s.blocks.iter().enumerate() {
        if b.evs.is_empty() && b.reorg == 0 {
            continue;
        }
        out += &format!("  block {i} (epoch {}): {:?}{}\n", E0 + (i as u64 / BLOCKS_PER_EPOCH_H) as u32, b.evs, if b.reorg > 0 { format!(" then reorg {}", b.reorg) } else { String::new() });
    }
    out
}

// ───────────────────────────── the tests ─────────────────────────────
/// The seed corpus of the default run: `SEED0 .. SEED0 + DEFAULT_CASES`. Recorded in `testnet/results/story-17-7/`.
pub const SEED0: u64 = 0x1707;
pub const DEFAULT_CASES: u64 = 40;
pub const RED_CASES: u64 = 400;

pub fn env_u64(name: &str, default: u64) -> u64 {
    match std::env::var(name) {
        Err(std::env::VarError::NotPresent) => default,
        Err(e) => panic!("{name} is not readable: {e}"),
        Ok(v) => v.trim().parse().unwrap_or_else(|e| panic!("{name}={v:?} is not a u64: {e}")),
    }
}

/// `(seed0, cases)` from `AGC_PROP_SEED` / `AGC_PROP_CASES`, checked: at least one case, and the range must not overflow.
pub fn seed_range(default_cases: u64) -> std::ops::Range<u64> {
    let seed0 = env_u64("AGC_PROP_SEED", SEED0);
    let cases = env_u64("AGC_PROP_CASES", default_cases);
    assert!(cases > 0, "AGC_PROP_CASES must be at least 1");
    seed0..seed0.checked_add(cases).expect("AGC_PROP_SEED + AGC_PROP_CASES overflows a u64")
}
