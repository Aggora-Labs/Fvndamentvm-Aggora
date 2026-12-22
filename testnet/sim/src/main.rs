//! archive/experiments/money-flow/RULES.md, executed at scale. No proofs: this is the chain's bookkeeping, run for
//! up to a billion wallets, with conservation checked exactly after every epoch.
//!
//! usage: agc-testnet-sim <wallets> <epochs> [threads] [--roster roster.csv] [--dump city_in.csv] [--plan plan.bin]
//!    or: agc-testnet-sim --wallets N [--epochs E] [--threads T] [--roster roster.csv] [--out plan.bin]   (E defaults to 3)
//!
//! `--plan` / `--out` (Story 2.8a) writes the replay plan: every spend's `(city, owed)` credit, one block per epoch, in
//! the order the rules produce them. `node/scripts/replay.sh` feeds it to the node. Format: see `write_plan`.
use phase1_math::{owed, KTable};
use std::time::Instant;

const A0: u64 = 1_000_000_000_000; // 1,000 AGC at 9 decimals
const SEED: u64 = 20_260_918;
const SHARD: u64 = 10_000_000;
const NONE: u32 = u32::MAX;

#[inline]
fn mix64(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}
#[inline]
fn rnd(tag: u64, x: u64) -> u64 { mix64(mix64(SEED ^ tag) ^ x) }
/// The frozen roster. A wallet's city is drawn in proportion to population: a uniform draw over
/// [0, total population) lands in exactly one city's range of the cumulative population.
/// With no roster file, every one of 15,000 cities has weight 1: the original uniform rule.
/// `country` is the roster's `country_iso2` (D-807: the chain file carries no continent).
struct Roster { cum: Vec<u64>, total: u64, name: Vec<String>, zone: Vec<String>, country: Vec<String>, pop: Vec<u64> }
impl Roster {
    fn uniform() -> Self {
        let n = 15_000;
        Roster { cum: (1..=n as u64).collect(), total: n as u64, name: vec![String::new(); n],
                 zone: vec![String::new(); n], country: vec![String::new(); n], pop: vec![1; n] }
    }
    fn load(path: &str) -> Self {
        let text = std::fs::read_to_string(path).expect("roster file");
        let mut lines = text.lines();
        let hdr: Vec<&str> = lines.next().unwrap().split(',').collect();
        let col = |n: &str| hdr.iter().position(|h| *h == n).unwrap();
        let (ci, pi, zi, ki) = (col("name"), col("population"), col("zone"), col("country_iso2"));
        let mut r = Roster { cum: vec![], total: 0, name: vec![], zone: vec![], country: vec![], pop: vec![] };
        for l in lines {
            let f = split_csv(l);
            let p: u64 = f[pi].parse::<f64>().unwrap() as u64;
            assert!(p > 0);
            r.total += p; r.cum.push(r.total); r.pop.push(p);
            r.name.push(f[ci].clone()); r.zone.push(f[zi].clone()); r.country.push(f[ki].clone());
        }
        r
    }
    fn len(&self) -> usize { self.cum.len() }
    #[inline]
    fn city(&self, w: u64) -> usize { let u = rnd(1, w) % self.total; self.cum.partition_point(|&c| c <= u) }
}

fn split_csv(line: &str) -> Vec<String> {
    let (mut out, mut cur, mut q) = (vec![], String::new(), false);
    for ch in line.chars() {
        match ch { '"' => q = !q, ',' if !q => { out.push(std::mem::take(&mut cur)); } _ => cur.push(ch) }
    }
    out.push(cur);
    out
}

/// Notes of one shard, as FIFO queues per wallet in a flat arena (free slots are reused).
struct Shard { amount: Vec<u64>, stamp: Vec<u16>, next: Vec<u32>, head: Vec<u32>, tail: Vec<u32>, free: u32 }

impl Shard {
    fn genesis(n: usize) -> Self {
        let mut s = Shard { amount: Vec::with_capacity(n * 2), stamp: Vec::with_capacity(n * 2),
            next: Vec::with_capacity(n * 2), head: vec![NONE; n], tail: vec![NONE; n], free: NONE };
        for i in 0..n { s.push(i, A0, 0); }
        s
    }
    fn alloc(&mut self, a: u64, st: u16) -> u32 {
        if self.free != NONE {
            let id = self.free; self.free = self.next[id as usize];
            self.amount[id as usize] = a; self.stamp[id as usize] = st; self.next[id as usize] = NONE; id
        } else {
            self.amount.push(a); self.stamp.push(st); self.next.push(NONE); (self.amount.len() - 1) as u32
        }
    }
    fn push(&mut self, i: usize, a: u64, st: u16) {
        let id = self.alloc(a, st);
        if self.tail[i] == NONE { self.head[i] = id } else { self.next[self.tail[i] as usize] = id }
        self.tail[i] = id;
    }
    /// Pop the oldest note if it predates epoch e.
    fn pop_before(&mut self, i: usize, e: u16) -> Option<(u64, u16)> {
        let id = self.head[i];
        if id == NONE || self.stamp[id as usize] >= e { return None; }
        let (a, st) = (self.amount[id as usize], self.stamp[id as usize]);
        self.head[i] = self.next[id as usize];
        if self.head[i] == NONE { self.tail[i] = NONE; }
        self.next[id as usize] = self.free; self.free = id;
        Some((a, st))
    }
    fn total(&self) -> u128 {
        let mut t = 0u128;
        for i in 0..self.head.len() { let mut id = self.head[i];
            while id != NONE { t += self.amount[id as usize] as u128; id = self.next[id as usize]; } }
        t
    }
    fn live_notes(&self) -> usize { let mut c = 0; for i in 0..self.head.len() { let mut id = self.head[i];
        while id != NONE { c += 1; id = self.next[id as usize]; } } c }
}

struct EpochStat { spends: u64, owed: u128 }

/// Run one shard through all epochs; returns its per-city counters and per-epoch stats.
type Credits = Vec<Vec<(u32, u64)>>;
fn run_shard(base: u64, n: u64, epochs: u16, k: &KTable, ro: &Roster, want_plan: bool) -> (Vec<u128>, Vec<EpochStat>, u128, usize, Vec<u64>, Credits) {
    let mut s = Shard::genesis(n as usize);
    let mut city_in = vec![0u128; ro.len()];
    let mut users = vec![0u64; ro.len()];
    for i in 0..n { users[ro.city(base + i)] += 1; }
    let mut stats = Vec::new();
    let mut credits: Credits = Vec::new();
    for e in 1..=epochs {
        let mut block: Vec<(u32, u64)> = Vec::new();
        let (mut spends, mut ow) = (0u64, 0u128);
        for i in 0..n {
            let w = base + i;
            let Some((a, st)) = s.pop_before(i as usize, e) else { continue };
            let o = owed(a as u128, k.k((e - st) as u32));
            let sp = a as u128 - o;
            let r = rnd(2, ((e as u64) << 40) | w);
            let v = sp * (10 + (r % 81)) as u128 / 100;
            let change = sp - v;
            let mut to = rnd(3, r) % n;
            if to == i { to = (i + 1) % n; }
            city_in[ro.city(w)] += o;
            if want_plan { block.push((u32::try_from(ro.city(w)).expect("city fits u32"), u64::try_from(o).expect("owed fits u64"))); }
            s.push(to as usize, v as u64, e);
            s.push(i as usize, change as u64, e);
            spends += 1; ow += o;
        }
        stats.push(EpochStat { spends, owed: ow });
        if want_plan { credits.push(block); }
    }
    let total = s.total();
    let live = s.live_notes();
    (city_in, stats, total, live, users, credits)
}

/// The plan file (Story 2.8a), all little-endian:
/// `"AGCPLAN1"` | wallets u64 | epochs u32 | cities u32 | seed u64 | blocks u32 (= epochs) |
/// per block: n u32, then n x (city u32, owed u64) | checksum u64 over every byte before it.
/// Block `e` is epoch `e`; within it, shard order then wallet order, as the rules produce the spends.
/// The checksum is `fold(h = mix64(h ^ word))` over 8-byte LE words (the last zero-padded) seeded with the byte count.
fn plan_checksum(bytes: &[u8]) -> u64 {
    let mut h = bytes.len() as u64;
    for c in bytes.chunks(8) {
        let mut w = [0u8; 8];
        w[..c.len()].copy_from_slice(c);
        h = mix64(h ^ u64::from_le_bytes(w));
    }
    h
}

fn write_plan(path: &str, wallets: u64, epochs: u16, cities: usize, shards: &[Credits]) {
    let mut b: Vec<u8> = Vec::new();
    b.extend_from_slice(b"AGCPLAN1");
    b.extend_from_slice(&wallets.to_le_bytes());
    b.extend_from_slice(&(epochs as u32).to_le_bytes());
    b.extend_from_slice(&u32::try_from(cities).expect("city count fits u32").to_le_bytes());
    b.extend_from_slice(&SEED.to_le_bytes());
    b.extend_from_slice(&(epochs as u32).to_le_bytes());
    for e in 0..epochs as usize {
        let n: usize = shards.iter().map(|s| s[e].len()).sum();
        b.extend_from_slice(&u32::try_from(n).expect("a block of more than 2^32 credits does not fit the plan format").to_le_bytes());
        for s in shards { for &(c, o) in &s[e] { b.extend_from_slice(&c.to_le_bytes()); b.extend_from_slice(&o.to_le_bytes()); } }
    }
    let ck = plan_checksum(&b);
    b.extend_from_slice(&ck.to_le_bytes());
    if let Err(e) = std::fs::write(path, &b) { eprintln!("cannot write plan {path}: {e}"); std::process::exit(1); }
    println!("plan {path}: {} bytes, checksum=0x{ck:016x}", b.len());
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let opt = |f: &str| args.iter().position(|a| a == f).map(|i| match args.get(i + 1) {
        Some(v) => v.clone(),
        None => { eprintln!("{f} needs a value"); std::process::exit(64) }
    });
    fn num<T: std::str::FromStr>(flag: &str, v: &str) -> T {
        v.replace('_', "").parse().unwrap_or_else(|_| { eprintln!("{flag} needs a whole number in range, got '{v}'"); std::process::exit(64) })
    }
    let named = opt("--wallets");
    let (n, epochs, threads): (u64, u16, usize) = if let Some(w) = named {
        (num("--wallets", &w),
         opt("--epochs").map(|e| num("--epochs", &e)).unwrap_or(3),
         opt("--threads").map(|t| num("--threads", &t)).unwrap_or(1))
    } else {
        if args.len() < 3 { eprintln!("usage: agc-testnet-sim <wallets> <epochs> [threads] [--roster f] [--dump f] [--plan f]"); std::process::exit(64); }
        (args[1].replace('_', "").parse().unwrap(), args[2].parse().unwrap(),
         args.get(3).and_then(|t| t.parse().ok()).unwrap_or(1))
    };
    if n == 0 || epochs == 0 { eprintln!("wallets and epochs must both be at least 1"); std::process::exit(64); }
    let dump = opt("--dump");
    let plan_path = opt("--plan").or_else(|| opt("--out"));
    let mut plan_blocks: Vec<Credits> = Vec::new();
    let ro = match opt("--roster") { Some(p) => Roster::load(&p), None => Roster::uniform() };
    let cities = ro.len();
    if plan_path.is_some() && cities != 28_414 {
        eprintln!("--plan/--out: a replay plan must be made over the 28,414-city roster (pass --roster Resources/city-zone-roster.csv); this roster has {cities}");
        std::process::exit(1);
    }
    let shard = n.min(SHARD);
    assert!(n % shard == 0, "wallets must be a multiple of the shard size ({shard})");
    let shards = n / shard;
    let k = KTable::build(epochs as u32 + 1);
    let want_plan = plan_path.is_some();
    let t0 = Instant::now();

    let mut city_in = vec![0u128; cities];
    let mut users = vec![0u64; cities];
    let mut stats: Vec<EpochStat> = (0..epochs).map(|_| EpochStat { spends: 0, owed: 0 }).collect();
    let (mut notes_total, mut live_notes) = (0u128, 0usize);
    let mut next = 0u64;
    while next < shards {
        let batch: Vec<u64> = (next..(next + threads as u64).min(shards)).collect();
        next += batch.len() as u64;
        let results: Vec<_> = std::thread::scope(|sc| {
            let hs: Vec<_> = batch.iter().map(|&b| { let (k, ro) = (&k, &ro); sc.spawn(move || run_shard(b * shard, shard, epochs, k, ro, want_plan)) }).collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        for (ci, st, tot, live, us, cr) in results {
            if want_plan { plan_blocks.push(cr); }
            for c in 0..cities { city_in[c] += ci[c]; users[c] += us[c]; }
            for (a, b) in stats.iter_mut().zip(st) { a.spends += b.spends; a.owed += b.owed; }
            notes_total += tot; live_notes += live;
        }
        eprintln!("  shards {next}/{shards}  {:.1}s", t0.elapsed().as_secs_f64());
    }
    let secs = t0.elapsed().as_secs_f64();

    // ── checks ──
    let supply = n as u128 * A0 as u128;
    let owed_total: u128 = stats.iter().map(|s| s.owed).sum();
    let city_total: u128 = city_in.iter().sum();
    let conserved = notes_total + city_total == supply;
    let accounted = city_total == owed_total;
    let assigned_all = users.iter().sum::<u64>() == n;
    let mut digest = 0u64;
    for (c, v) in city_in.iter().enumerate() { digest = mix64(digest ^ mix64(c as u64) ^ (*v as u64)); }
    let spends: u64 = stats.iter().map(|s| s.spends).sum();
    let nonzero = city_in.iter().filter(|v| **v > 0).count();
    // proportionality: realised users vs n * pop / total
    let (mut worst_rel, mut worst_c) = (0f64, 0usize);
    for c in 0..cities {
        let exp = n as f64 * ro.pop[c] as f64 / ro.total as f64;
        let rel = (users[c] as f64 - exp).abs() / exp;
        if rel > worst_rel { worst_rel = rel; worst_c = c; }
    }

    println!("wallets={n} epochs={epochs} cities={cities} shards={shards} threads={threads}");
    for (e, s) in stats.iter().enumerate() {
        println!("  epoch {:>2}: spends={:>13} owed_to_cities={:>22} units ({:.3} AGC)", e + 1, s.spends, s.owed, s.owed as f64 / 1e9);
    }
    println!("spends_total={spends} wall_s={secs:.1} spends_per_s={:.0} live_notes={live_notes}", spends as f64 / secs);
    println!("supply={supply} notes={notes_total} cities={city_total}");
    println!("CHECK conservation (notes + cities == supply): {}", if conserved { "PASS" } else { "FAIL" });
    println!("CHECK accounting   (sum city_in == sum owed): {}", if accounted { "PASS" } else { "FAIL" });
    println!("CHECK every wallet assigned to exactly one city: {}", if assigned_all { "PASS" } else { "FAIL" });
    println!("cities_receiving={nonzero}/{cities}  users/city min={} max={}  worst deviation from population share: {:.3}% ({} , expected {:.0}, got {})",
        users.iter().min().unwrap(), users.iter().max().unwrap(), worst_rel * 100.0, ro.name[worst_c],
        n as f64 * ro.pop[worst_c] as f64 / ro.total as f64, users[worst_c]);
    // by zone and by country
    for (label, key) in [("zone", 0), ("country", 1)] {
        let mut groups: std::collections::BTreeMap<String, (u64, u64, u128, u64)> = Default::default();
        for c in 0..cities {
            let g = if key == 0 { ro.zone[c].clone() } else { ro.country[c].clone() };
            let e = groups.entry(g).or_default();
            e.0 += 1; e.1 += users[c]; e.2 += city_in[c]; e.3 += ro.pop[c];
        }
        println!("by {label}: name | cities | population | users | demurrage to its cities (AGC) | AGC per user");
        for (g, (nc, us, d, pop)) in &groups {
            println!("  {g:<14} | {nc:>6} | {pop:>13} | {us:>12} | {:>18.3} | {:>8.3}", *d as f64 / 1e9, *d as f64 / 1e9 / *us as f64);
        }
    }
    println!("digest=0x{digest:016x}");
    if let Some(p) = &plan_path {
        write_plan(p, n, epochs, cities, &plan_blocks);
    }
    if let Some(p) = dump {
        let mut out = String::from("city,name,zone,country,population,users,city_in_units\n");
        for c in 0..cities {
            out += &format!("{c},\"{}\",{},{},{},{},{}\n", ro.name[c], ro.zone[c], ro.country[c], ro.pop[c], users[c], city_in[c]);
        }
        std::fs::write(&p, out).unwrap();
        println!("dumped {p}");
    }
    if !(conserved && accounted && assigned_all) { std::process::exit(1); }
}
