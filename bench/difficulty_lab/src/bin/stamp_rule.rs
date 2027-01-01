//! The tables of RESULTS.md, "How far below its parents a stamp may be". `[CANDIDATE]` `[SIMULATION]`
//!   cargo +1.95.0 run --release --no-default-features --bin stamp_rule -- majority 36   (seconds of search a cell; 108 cells, 4 at a time)
//!   ... -- rise-cap 240 | -- low 20 | -- honest

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use agc_difficulty_lab::stamp_rule::*;

const RULES: [Rule; 9] = [
    Rule::Today,
    Rule::Parent(0),
    Rule::Parent(60),
    Rule::Parent(120),
    Rule::Parent(240),
    Rule::High11(60),
    Rule::High11(120),
    Rule::High11(240),
    Rule::Measure,
];

/// Runs `job` for 0..n on four threads and prints its lines in order.
fn table(n: usize, job: impl Fn(usize) -> String + Sync) {
    let (next, lines) = (AtomicUsize::new(0), Mutex::new(vec![String::new(); n]));
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                if i >= n {
                    break;
                }
                let line = job(i);
                lines.lock().unwrap()[i] = line;
            });
        }
    });
    for l in lines.into_inner().unwrap() {
        println!("{l}");
    }
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

/// The fastest mean block time a majority finds alone.
fn majority(secs: f64) {
    let mut jobs = vec![];
    for rule in RULES {
        for rate in [1e5, 1e6, 1e7] {
            for share in [0.51, 0.6, 0.75, 0.9] {
                jobs.push((rule, rate, share));
            }
        }
    }
    table(jobs.len(), |i| {
        let (rule, rate, share) = jobs[i];
        let score = |p: &Play| mean_block_time(p, rule, rate, share, 5_000, None);
        let (p, best, tried) = search(&score, &[known_warp(), hold_then_ramp(4_000), honest()], secs, i as u64 + 1);
        let long = mean_block_time(&p, rule, rate, share, 20_000, None);
        let random = median((0..9).map(|k| mean_block_time(&p, rule, rate, share, 5_000, Some(&mut Rng(k)))).collect());
        format!("{rule:?} {rate:.0e} H/s {share}: known warp {:.2}, best {best:.2}, over 20,000 blocks {long:.2}, random solves {random:.2} ({tried} plays) {p:?}", score(&known_warp()))
    });
}

/// What of the rest is the rise cap's: the same search under other caps.
fn rise_cap(secs: f64) {
    let caps = [1_010u128, 1_012, 1_020, 1_050, 2_000, 1_000_000];
    let jobs: Vec<(Rule, u128)> = caps.iter().map(|c| (Rule::High11(FTL), *c)).chain([(Rule::Parent(60), 1_010), (Rule::Parent(0), 1_010)]).collect();
    table(jobs.len(), |i| {
        let (rule, rise) = jobs[i];
        let start = || {
            let mut c = Chain::settled(1e6, rule);
            c.rise = rise;
            c
        };
        let score = |p: &Play| alone(p, start(), 6e5, 6_000, None);
        let (p, best, tried) = search(&score, &[known_warp(), hold_then_ramp(4_000), hold_then_ramp(1_000)], secs, i as u64 + 4_242);
        format!("{rule:?} cap {rise}: best {best:.2}, over 30,000 blocks {:.2} ({tried} plays) {p:?}", alone(&p, start(), 6e5, 30_000, None))
    });
}

/// The low-stamp play (DW-1912), and minorities.
fn low(secs: f64) {
    println!("# the target after a stay of blocks at the lowest stamp, over the target before; the next honest block's wait; the time back (medians of 21)");
    let mut jobs = vec![];
    for share in [0.51, 0.6, 0.75, 0.9] {
        for stay in [90u32, 300, 600] {
            for rule in RULES {
                jobs.push((share, stay, rule));
            }
        }
    }
    table(jobs.len(), |i| {
        let (share, stay, rule) = jobs[i];
        let left = 1e6 * (1.0 - share);
        let (mut r, mut ratio, mut wait, mut back) = (Rng(7), vec![], vec![], vec![]);
        for _ in 0..21 {
            let (mut c, _) = mixed(&always_low(), rule, 1e6, share, stay, &mut r);
            let d = c.next_target();
            ratio.push(d as f64 / 6e7);
            wait.push(d as f64 / left / 3600.0);
            let t0 = c.clock;
            for _ in 0..3_000 {
                let d = c.next_target();
                if d as f64 <= 2.0 * 60.0 * left {
                    break;
                }
                c.clock += d as f64 / left;
                let s = (c.clock as u64).max(c.low());
                c.push(s, d);
            }
            back.push((c.clock - t0) / 3600.0);
        }
        format!("{share} stay {stay} {rule:?}: {:.2} times, wait {:.2} h, back after {:.1} h", median(ratio), median(wait), median(back))
    });
    println!("# searched: the play that leaves the highest target after 300 public blocks");
    let jobs: Vec<(f64, Rule)> = [0.51, 0.75, 0.9].into_iter().flat_map(|s| RULES.map(|r| (s, r))).collect();
    let after = |p: &Play, rule, share, seeds: std::ops::Range<u64>| {
        let n = (seeds.end - seeds.start) as f64;
        seeds.map(|k| mixed(p, rule, 1e6, share, 300, &mut Rng(k)).0.next_target() as f64 / 6e7).sum::<f64>() / n
    };
    table(jobs.len(), |i| {
        let (share, rule) = jobs[i];
        let (p, _, tried) = search(&|p: &Play| 1.0 / after(p, rule, share, 0..3), &[always_low(), honest()], secs, i as u64 + 50);
        format!("{share} {rule:?}: found {:.2}, always low {:.2} ({tried} plays)", after(&p, rule, share, 100..121), after(&always_low(), rule, share, 100..121))
    });
    println!("# a minority on the public chain: slowest and fastest mean block time found, on fresh seeds (100,000 blocks)");
    let jobs: Vec<(f64, Rule)> = [0.0, 0.1, 0.3, 0.45].into_iter().flat_map(|s| RULES.map(|r| (s, r))).collect();
    table(jobs.len(), |i| {
        let (share, rule) = jobs[i];
        let mut line = format!("{share} {rule:?}:");
        for (name, slow) in [("slowest", true), ("fastest", false)] {
            let score = |p: &Play| {
                let mean = (0..2).map(|k| mixed(p, rule, 1e6, share, 4_000, &mut Rng(k)).1).sum::<f64>() / 8_000.0;
                if slow { 1.0 / mean } else { mean }
            };
            let p = if share == 0.0 { honest() } else { search(&score, &[always_low(), known_warp(), hold_then_ramp(2_000)], secs, i as u64 + 900).0 };
            line += &format!(" {name} {:.2}", (500..510).map(|k| mixed(&p, rule, 1e6, share, 10_000, &mut Rng(k)).1).sum::<f64>() / 1e5);
        }
        line
    });
    println!("# a minority's hidden branch against the public chain, 300 races of 48 h");
    let jobs: Vec<(f64, Rule)> = [0.1, 0.3, 0.45].into_iter().flat_map(|s| RULES.map(|r| (s, r))).collect();
    table(jobs.len(), |i| {
        let (share, rule) = jobs[i];
        let play = if rule == Rule::Today { known_warp() } else { hold_then_ramp(4_000) };
        let (mut r, mut won, mut blocks) = (Rng(5), [0u32; 2], 0);
        for _ in 0..300 {
            let mut hidden = Chain::settled(1e6, rule);
            let mut public = hidden.clone();
            let mut p = Player::new(&play);
            let (mut work, mut heights, mut ahead) = ([0f64; 2], 0, [false; 2]);
            let (mut dh, mut dp) = (hidden.next_target(), public.next_target());
            let mut th = hidden.clock + r.exp() * dh as f64 / (1e6 * share);
            let mut tp = public.clock + r.exp() * dp as f64 / (1e6 * (1.0 - share));
            while th.min(tp) < START as f64 + 172_800.0 {
                if th < tp {
                    hidden.clock = th;
                    let s = p.stamp(&hidden);
                    hidden.push(s, dh);
                    work[0] += dh as f64;
                    dh = hidden.next_target();
                    th += r.exp() * dh as f64 / (1e6 * share);
                    blocks += 1;
                } else {
                    public.clock = tp;
                    let s = (tp as u64).max(public.low());
                    public.push(s, dp);
                    work[1] += dp as f64;
                    heights += 1;
                    dp = public.next_target();
                    tp += r.exp() * dp as f64 / (1e6 * (1.0 - share));
                }
                if work[0] > work[1] {
                    ahead[0] |= heights >= 10;
                    ahead[1] |= heights >= 100;
                }
            }
            won[0] += u32::from(ahead[0]);
            won[1] += u32::from(ahead[1]);
        }
        format!("{share} {rule:?}: heavier after 10 public blocks in {} races, after 100 in {}; {} hidden blocks", won[0], won[1], blocks / 300)
    });
}

/// Honest miners: a change of hash rate and a stall with true clocks, then a network of nodes whose clocks are wrong.
fn honest_miners() {
    println!("# blocks in the 24 hours after the event, true clocks, mean of 20 runs");
    for (name, rate, stall) in [("halves", 0.5, 0.0), ("doubles", 2.0, 0.0), ("a pool of 90 % leaves", 0.1, 0.0), ("a stall of a day", 1.0, 86_400.0)] {
        for rule in RULES {
            let mut total = 0;
            for k in 0..20 {
                let mut r = Rng(k);
                let (mut c, _) = mixed(&honest(), rule, 1e6, 0.0, 200, &mut r);
                c.clock += stall;
                let end = c.clock + 86_400.0;
                loop {
                    let d = c.next_target();
                    c.clock += r.exp() * d as f64 / (1e6 * rate);
                    if c.clock > end {
                        break;
                    }
                    let s = (c.clock as u64).max(c.low());
                    c.push(s, d);
                    total += 1;
                }
            }
            println!("{name}: {rule:?} {:.1}", total as f64 / 20.0);
        }
    }
    println!("# 24 honest nodes, clocks spread evenly over -E..E s, 20,000 blocks at 60 s; an attacker stamps at the limit of the slowest, a middle or the fastest node");
    println!("# refused: honest blocks that a node holding the parent refuses at birth; bare clock: blocks the rule itself would refuse if the miner stamped its own clock; orphans: all per 1,000 honest blocks");
    for error in [2i64, 60, 240] {
        for (share, aim) in [(0.0, 0), (0.1, 0), (0.1, 12), (0.1, 23), (0.3, 0), (0.3, 12), (0.3, 23)] {
            for rule in RULES {
                let (refused, bare, orphans) = network(error, share, aim, rule);
                println!("E {error}, attacker {share} at node {aim}: {rule:?} refused {refused:.2}, bare clock {bare:.2}, orphans {orphans:.1}");
            }
        }
    }
}

struct Block {
    parent: usize,
    height: u32,
    stamp: u64,
    honest: bool,
    /// The last 11 stamps of its chain, its own the newest.
    last: [u64; MEDIAN],
}

fn network(error: i64, share: f64, aim: usize, rule: Rule) -> (f64, f64, f64) {
    const NODES: usize = 24;
    let clock_of: Vec<i64> = (0..NODES).map(|i| -error + 2 * error * i as i64 / (NODES as i64 - 1)).collect();
    // (the lowest stamp by the median, the lowest by the rule)
    let floors = |b: &Block| {
        let mut v = b.last;
        v.sort_unstable();
        let by_rule = match rule {
            Rule::Parent(x) => b.last[MEDIAN - 1] - x,
            Rule::High11(x) => v[MEDIAN - 1] - x,
            _ => 0,
        };
        (v[MEDIAN / 2] + 1, by_rule)
    };
    let mut blocks = vec![Block { parent: 0, height: 0, stamp: START, honest: true, last: std::array::from_fn(|i| START - 600 + 60 * i as u64) }];
    let (mut tip, mut held) = (vec![0usize; NODES], vec![vec![true]; NODES]);
    let mut waiting: Vec<Vec<usize>> = vec![vec![]; NODES];
    let (mut r, mut clock) = (Rng(11), START as f64);
    let (mut refused, mut bare, mut honest) = (0, 0, 0);
    for _ in 0..20_000 {
        clock += r.exp() * 60.0;
        let now = clock as i64;
        // a node takes a block when it holds the parent and the stamp is inside its own limit; what it refused, it is offered again
        for i in 0..NODES {
            loop {
                let ready = waiting[i].iter().position(|x| held[i][blocks[*x].parent] && blocks[*x].stamp as i64 <= now + clock_of[i] + FTL as i64);
                let Some(k) = ready else { break };
                let x = waiting[i].remove(k);
                held[i][x] = true;
                if blocks[x].height > blocks[tip[i]].height {
                    tip[i] = x;
                }
            }
            let height = blocks[tip[i]].height;
            waiting[i].retain(|x| blocks[*x].height + 50 > height);
        }
        let attacks = r.f() < share;
        let who = r.below(NODES as u64) as usize;
        let from = if attacks { *tip.iter().max_by_key(|x| blocks[**x].height).unwrap() } else { tip[who] };
        let (by_median, by_rule) = floors(&blocks[from]);
        let own = if attacks { now + clock_of[aim] + FTL as i64 } else { now + clock_of[who] } as u64;
        if !attacks {
            honest += 1;
            bare += u32::from(own >= by_median && own < by_rule);
        }
        let stamp = own.max(by_median).max(by_rule);
        let mut last = blocks[from].last;
        last.rotate_left(1);
        last[MEDIAN - 1] = stamp;
        let (id, height) = (blocks.len(), blocks[from].height + 1);
        blocks.push(Block { parent: from, height, stamp, honest: !attacks, last });
        let mut somebody = false;
        for i in 0..NODES {
            held[i].push(false);
            if held[i][from] && stamp as i64 <= now + clock_of[i] + FTL as i64 {
                held[i][id] = true;
                if height > blocks[tip[i]].height {
                    tip[i] = id;
                }
            } else {
                somebody |= held[i][from] && (attacks || i != who);
                waiting[i].push(id);
            }
        }
        refused += u32::from(!attacks && somebody);
    }
    let mut x = *tip.iter().max_by_key(|x| blocks[**x].height).unwrap();
    let mut kept = 0;
    while x != 0 {
        kept += u32::from(blocks[x].honest);
        x = blocks[x].parent;
    }
    let per = |n: u32| f64::from(n) * 1_000.0 / f64::from(honest);
    (per(refused), per(bare), per(honest - kept))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let secs = args.get(2).map_or(20.0, |s| s.parse().expect("seconds"));
    match args.get(1).map(String::as_str) {
        Some("majority") => majority(secs),
        Some("rise-cap") => rise_cap(secs),
        Some("low") => low(secs),
        Some("honest") => honest_miners(),
        _ => eprintln!("majority SECS, rise-cap SECS, low SECS or honest"),
    }
}
