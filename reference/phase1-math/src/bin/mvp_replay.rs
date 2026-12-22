//! Story 6.0: **the model replay of the MVP acceptance scenario** (`testnet/scripts/agc_live.py mvp`).
//!
//! The harness records what it DID to the live ten-node network as a line-based event log and feeds it here; this binary replays
//! the same inputs through the crate's own arithmetic (`Treasury`, `Award`, `FoundationState`, `owed`: the one copy of every rule,
//! NFR4) and prints the counters the model says the network must hold. The harness then diffs every city counter to the unit.
//! The check is against the MODEL, never against another node.
//!
//! ```text
//! cargo run --release --bin mvp_replay -- events.txt
//! ```
//!
//! ## Input (one event per line; `#` starts a comment; heights never decrease)
//!
//! ```text
//! epoch_blocks N                        blocks per epoch (localnet: 10); first line
//! first_release_depth N                 blocks a first sync must be buried (localnet: 3)
//! at H payment CITY OWED [AGE AMT...]   a payment published (city, owed, age); with AGE and candidate note amounts the model also
//!                                       requires some AMT whose owed(AMT, k(AGE)) is OWED (the frozen k table)
//! at H award CITY TOTAL EXPIRY WIRE LABEL BPS,BPS,...
//! at H sync LABEL WIRE
//! at H release LABEL BPS WIRE
//! at H cancel LABEL WIRE
//! at H fpay AMOUNT FEE                  a Foundation payment (the balance falls by AMOUNT + FEE; paid rises by one)
//! refuse at H <award|sync|release|cancel> ...   the model MUST refuse it (the node did); exits non-zero if it would accept
//! probe CITY H WIRE                     print the largest award total the model accepts from CITY at the block of height H
//! end H                                 settle the Foundation through the epoch of H and print the final state
//! ```
//!
//! WIRE is the item's wire size in bytes: its fee is `FEE_PRICE_PER_BYTE x WIRE`, drawn from its city (D-128). A signature, a hash-chain
//! link and a proof are NOT modelled (they are the node's, and the model takes their verdict from the harness: an item the harness
//! recorded was accepted by the node; a `refuse` line is a refusal the model must reach on the MONEY rules alone).
//!
//! ## Order
//!
//! Exactly the node's (`judge_items`): at a block's first height of an epoch the Foundation settles (mint if due, decay, the equal
//! split over that epoch's 300 cities) and every city it credits has its epoch OPENED first (the cap is a snapshot of the boundary);
//! then the block's payments' credits; a touched city's expired and settled awards are pruned; then awards, stage actions, cancellations;
//! then the Foundation's payments. The harness writes a block's lines in that order.
//!
//! ⚠️ A model of the MONEY only. It proves the arithmetic of the counters; it says nothing of proofs, signatures or propagation.

use std::{
    collections::{BTreeMap, HashMap},
    process::ExitCode,
};

use phase1_math::{
    epoch_at_height_in, foundation::FoundationState, next_checkpoint, owed, permutation::permutation_from_le_bytes, Award, AwardTerms,
    KTable, Treasury, CITY_COUNT, COIN, FEE_PRICE_PER_BYTE, MAX_AWARD_EXPIRY_EPOCHS,
};

/// A minimal RFC-4180 line splitter (a city name may carry a comma inside quotes).
fn csv_fields(line: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted) = (Vec::new(), String::new(), false);
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            },
            (true, '"') => quoted = false,
            (false, '"') => quoted = true,
            (false, ',') => out.push(std::mem::take(&mut cur)),
            (_, c) => cur.push(c),
        }
    }
    out.push(cur);
    out
}

/// The genesis rate of every roster city in base units a year (its own frozen `agc_per_year × COIN`, Story 1.24, D-809 item 7), in
/// file order (the city id is the row index).
fn load_rates(csv: &str) -> Result<Vec<u128>, String> {
    let mut lines = csv.lines();
    let header = csv_fields(lines.next().ok_or("empty roster")?);
    let col = header.iter().position(|h| h == "agc_per_year").ok_or("the roster has no agc_per_year column")?;
    let rates: Vec<u128> = lines
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let f = csv_fields(l);
            let v = f.get(col).map(String::as_str).unwrap_or("");
            // Digits only: Rust's parse would take a leading '+'.
            Some(v).filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit())).and_then(|v| v.parse::<u128>().ok()).filter(|&a| a > 0).and_then(|a| a.checked_mul(COIN)).ok_or_else(|| format!("bad agc_per_year {v:?}"))
        })
        .collect::<Result<_, _>>()?;
    if rates.len() != CITY_COUNT {
        return Err(format!("the roster holds {} cities, expected {CITY_COUNT}", rates.len()));
    }
    Ok(rates)
}

#[derive(Clone)]
struct Row {
    award: Award,
    schedule: Vec<u16>,
    expiry: u32,
    /// The height of the block that carried the first sync, once synced.
    synced_at: Option<u64>,
}

/// One city: its treasury and the awards it has registered (by the harness's label), live or settled but not yet pruned.
#[derive(Clone)]
struct City {
    t: Treasury,
    awards: BTreeMap<String, Row>,
}

struct Model {
    epoch_blocks: u64,
    first_release_depth: u64,
    perm: Vec<u16>,
    rates: Vec<u128>,
    k: Option<KTable>,
    found: FoundationState,
    settled: Option<u64>,
    paid: u64,
    paid_out: u128,
    spilled: u128,
    owed_total: u128,
    payments_seen: usize,
    cities: HashMap<u32, City>,
    refusals_confirmed: usize,
    /// Awards pruned to a tombstone, as (label, the expiry the award carried): the node keeps the tombstone only until its expiry has passed
    /// (Story 9.6, `AwardRegistry::drop_tombstones`: dropped when `epoch > expiry`), so `end` lists only those still held (Story 17.2, DW-982).
    labels_pruned: Vec<(String, u32)>,
}

impl Model {
    fn epoch(&self, h: u64) -> u32 {
        epoch_at_height_in(h, self.epoch_blocks)
    }

    fn city_mut(&mut self, c: u32) -> Result<&mut City, String> {
        let rate = *self.rates.get(c as usize).ok_or_else(|| format!("city {c} is not on the roster"))?;
        Ok(self.cities.entry(c).or_insert_with(|| City { t: Treasury::new(rate, 0), awards: BTreeMap::new() }))
    }

    /// A city is TOUCHED in `epoch` (by a credit or an item of its own): its epoch is opened FIRST (the cap is the boundary's snapshot),
    /// then its settled and expired awards are pruned (`mechanisms.md` section 5 item 10: before the items are judged).
    fn touch(&mut self, c: u32, epoch: u32) -> Result<(), String> {
        let mut pruned = Vec::new();
        {
            let city = self.city_mut(c)?;
            if city.t.cap_epoch != Some(epoch) {
                city.t.open_epoch(epoch).map_err(|e| format!("city {c}: {e}"))?;
            }
            let labels: Vec<String> = city.awards.keys().cloned().collect();
            for l in labels {
                let row = city.awards.get_mut(&l).expect("just listed");
                if row.award.settled {
                    let ex = row.expiry;
                    city.awards.remove(&l);
                    pruned.push((l, ex));
                } else if epoch > row.expiry {
                    let mut t = city.t.clone();
                    let mut a = row.award.clone();
                    t.expire(&mut a, epoch).map_err(|e| format!("city {c}: pruning {l}: {e}"))?;
                    city.t = t;
                    let ex = row.expiry;
                    city.awards.remove(&l);
                    pruned.push((l, ex));
                }
            }
        }
        self.labels_pruned.extend(pruned);
        Ok(())
    }

    /// Settles every epoch up to and including `epoch` that has not been settled: the Foundation's boundary (mint, decay, spill).
    fn settle_to(&mut self, epoch: u32) -> Result<(), String> {
        let from = self.settled.map_or(0, |s| s + 1);
        for e in from..=u64::from(epoch) {
            let (_, credits) = self.found.settle_epoch(&self.perm, e);
            let e32 = u32::try_from(e).map_err(|_| "epoch over u32".to_string())?;
            for (c, amount) in credits {
                self.touch(u32::from(c), e32)?;
                self.city_mut(u32::from(c))?.t.credit_demurrage(amount);
                self.spilled += amount;
            }
            self.settled = Some(e);
        }
        Ok(())
    }

    fn apply(&mut self, ev: &Event) -> Result<(), String> {
        let epoch = self.epoch(ev.height);
        self.settle_to(epoch)?;
        match &ev.what {
            What::Payment { city, owed: o, age, amounts } => {
                if let (Some(age), false) = (age, amounts.is_empty()) {
                    let k = self.k.as_ref().ok_or("no k table loaded, but a payment named candidate note amounts")?;
                    let kk = k.k(*age);
                    if !amounts.iter().any(|a| owed(u128::from(*a), kk) == u128::from(*o)) {
                        return Err(format!(
                            "payment (city {city}, owed {o}, age {age}): no candidate note {amounts:?} has owed(amount, k(age)) = {o}"
                        ));
                    }
                }
                self.touch(*city, epoch)?;
                self.city_mut(*city)?.t.credit_demurrage(u128::from(*o));
                self.owed_total += u128::from(*o);
                self.payments_seen += 1;
                Ok(())
            },
            What::Award { city, total, expiry, wire, label, schedule } => {
                self.touch(*city, epoch)?;
                let fee = FEE_PRICE_PER_BYTE * u128::from(*wire);
                let c = self.city_mut(*city)?;
                let mut next = c.clone();
                // The model's own shape and window rules (`AwardTerms`), then the claim under the cap and the fee, in the node's order.
                let terms = AwardTerms {
                    code: [0; 32],
                    city: *city,
                    total: *total,
                    schedule: schedule.clone(),
                    commitment: [0; 32],
                    expiry_epoch: *expiry,
                };
                terms.validate_shape().map_err(str::to_string)?;
                terms.check_expiry_window(epoch).map_err(str::to_string)?;
                if next.awards.contains_key(label) {
                    return Err(format!("award {label}: duplicate label"));
                }
                let mut award = Award::new(*total, *expiry);
                next.t.claim(&mut award, epoch).map_err(str::to_string)?;
                next.t.charge_fee(fee, epoch).map_err(str::to_string)?;
                next.awards.insert(label.clone(), Row { award, schedule: schedule.clone(), expiry: *expiry, synced_at: None });
                *c = next;
                Ok(())
            },
            What::Sync { label, wire } => {
                let fee = FEE_PRICE_PER_BYTE * u128::from(*wire);
                let city = self.find_city(label)?;
                self.touch(city, epoch)?;
                let c = self.city_mut(city)?;
                let mut next = c.clone();
                let row = next.awards.get_mut(label).ok_or_else(|| format!("sync: no live award {label} (never registered, or pruned)"))?;
                if row.award.settled {
                    return Err("sync: the award is settled".into());
                }
                if epoch > row.expiry {
                    return Err("sync: the award has expired".into());
                }
                if row.synced_at.is_some() {
                    return Err("sync: the award is already synced".into());
                }
                row.synced_at = Some(ev.height);
                next.t.charge_fee_uncapped(fee, epoch).map_err(str::to_string)?;
                *c = next;
                Ok(())
            },
            What::Release { label, bps, wire } => {
                let fee = FEE_PRICE_PER_BYTE * u128::from(*wire);
                let (city, depth) = (self.find_city(label)?, self.first_release_depth);
                self.touch(city, epoch)?;
                let c = self.city_mut(city)?;
                let mut next = c.clone();
                let row = next.awards.get_mut(label).ok_or_else(|| format!("release: no live award {label} (never registered, or pruned)"))?;
                let synced = row.synced_at.ok_or("release: the award has not been synced")?;
                if row.award.progress_bps == 0 && ev.height.saturating_sub(1).saturating_sub(synced) < depth {
                    return Err("release: the first release waits until its sync is deep enough".into());
                }
                if next_checkpoint(&row.schedule, row.award.progress_bps) != Some(*bps) {
                    return Err("release: bps is not the next checkpoint of the schedule".into());
                }
                let mut award = row.award.clone();
                next.t.release_tranche_minting(&mut award, *bps, epoch).map_err(str::to_string)?;
                next.t.charge_fee_uncapped(fee, epoch).map_err(str::to_string)?;
                next.awards.get_mut(label).expect("present").award = award;
                *c = next;
                Ok(())
            },
            What::Cancel { label, wire } => {
                let fee = FEE_PRICE_PER_BYTE * u128::from(*wire);
                let city = self.find_city(label)?;
                self.touch(city, epoch)?;
                let c = self.city_mut(city)?;
                let mut next = c.clone();
                let row = next.awards.get_mut(label).ok_or_else(|| format!("cancel: no live award {label} (never registered, or pruned)"))?;
                if epoch > row.expiry {
                    return Err("cancel: the award has expired".into());
                }
                let mut award = row.award.clone();
                next.t.cancel(&mut award).map_err(str::to_string)?;
                next.t.charge_fee_uncapped(fee, epoch).map_err(str::to_string)?;
                next.awards.get_mut(label).expect("present").award = award;
                *c = next;
                Ok(())
            },
            What::FoundationPay { amount, fee } => {
                let needed = u128::from(*amount) + u128::from(*fee);
                if u128::from(*amount) < phase1_math::MIN_FOUNDATION_PAYMENT {
                    return Err("foundation payment: below MIN_FOUNDATION_PAYMENT".into());
                }
                self.found.balance = self
                    .found
                    .balance
                    .checked_sub(needed)
                    .ok_or_else(|| format!("foundation payment: {needed} exceeds the balance {}", self.found.balance))?;
                self.paid += 1;
                self.paid_out += needed;
                Ok(())
            },
        }
    }

    fn find_city(&self, label: &str) -> Result<u32, String> {
        self.cities
            .iter()
            .find(|(_, c)| c.awards.contains_key(label))
            .map(|(id, _)| *id)
            .ok_or_else(|| format!("no live award {label} (never registered, or pruned)"))
    }

    /// The largest `total` an award from `city` is accepted at, at the block of height `h` with `wire` bytes (the cap, `available`, the fee).
    fn probe(&mut self, city: u32, h: u64, wire: u64) -> Result<u128, String> {
        let epoch = self.epoch(h);
        self.settle_to(epoch)?;
        self.touch(city, epoch)?;
        let fee = FEE_PRICE_PER_BYTE * u128::from(wire);
        let t0 = self.city_mut(city)?.t.clone();
        let ok = |total: u128| -> bool {
            let mut t = t0.clone();
            let mut a = Award::new(total, epoch + MAX_AWARD_EXPIRY_EPOCHS.min(5));
            total >= phase1_math::MIN_AWARD_TOTAL && t.claim(&mut a, epoch).is_ok() && t.charge_fee(fee, epoch).is_ok()
        };
        let (mut lo, mut hi) = (0u128, t0.try_available(epoch)?.saturating_add(1));
        // ok is monotone in total: bisect for the largest accepted.
        if !ok(phase1_math::MIN_AWARD_TOTAL) {
            return Ok(0);
        }
        lo = lo.max(phase1_math::MIN_AWARD_TOTAL);
        while lo + 1 < hi {
            let mid = lo + (hi - lo) / 2;
            if ok(mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        Ok(lo)
    }
}

enum What {
    Payment { city: u32, owed: u64, age: Option<u32>, amounts: Vec<u64> },
    Award { city: u32, total: u128, expiry: u32, wire: u64, label: String, schedule: Vec<u16> },
    Sync { label: String, wire: u64 },
    Release { label: String, bps: u16, wire: u64 },
    Cancel { label: String, wire: u64 },
    FoundationPay { amount: u64, fee: u64 },
}

struct Event {
    height: u64,
    what: What,
}

fn num<T: std::str::FromStr>(tok: Option<&&str>, what: &str) -> Result<T, String> {
    tok.ok_or_else(|| format!("missing {what}"))?.parse().map_err(|_| format!("{what} is not a number"))
}

/// Parses the tail of an `at H <kind> ...` line (`kind` and its arguments).
fn parse_event(height: u64, toks: &[&str]) -> Result<Event, String> {
    let kind = *toks.first().ok_or("missing the event kind")?;
    let a = &toks[1..];
    let what = match kind {
        "payment" => {
            let amounts: Vec<u64> = a.iter().skip(3).map(|x| x.parse().map_err(|_| "a candidate amount is not a number".to_string())).collect::<Result<_, _>>()?;
            What::Payment { city: num(a.first(), "city")?, owed: num(a.get(1), "owed")?, age: a.get(2).map(|x| x.parse()).transpose().map_err(|_| "age")?, amounts }
        },
        "award" => What::Award {
            city: num(a.first(), "city")?,
            total: num(a.get(1), "total")?,
            expiry: num(a.get(2), "expiry")?,
            wire: num(a.get(3), "wire")?,
            label: a.get(4).ok_or("missing label")?.to_string(),
            schedule: a
                .get(5)
                .ok_or("missing schedule")?
                .split(',')
                .map(|x| x.parse().map_err(|_| "a schedule entry is not a number".to_string()))
                .collect::<Result<_, _>>()?,
        },
        "sync" => What::Sync { label: a.first().ok_or("missing label")?.to_string(), wire: num(a.get(1), "wire")? },
        "release" => What::Release { label: a.first().ok_or("missing label")?.to_string(), bps: num(a.get(1), "bps")?, wire: num(a.get(2), "wire")? },
        "cancel" => What::Cancel { label: a.first().ok_or("missing label")?.to_string(), wire: num(a.get(1), "wire")? },
        "fpay" => What::FoundationPay { amount: num(a.first(), "amount")?, fee: num(a.get(1), "fee")? },
        other => return Err(format!("unknown event kind {other:?}")),
    };
    Ok(Event { height, what })
}

fn load_perm(path: &str) -> Result<Vec<u16>, String> {
    let raw = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    permutation_from_le_bytes(&raw).ok_or_else(|| format!("{path} is not the frozen permutation's byte format"))
}

/// Runs a whole event log. Returns the printed lines.
fn run(log: &str, perm: Vec<u16>, rates: Vec<u128>, k: Option<KTable>) -> Result<Vec<String>, String> {
    let mut m = Model {
        epoch_blocks: 0,
        first_release_depth: 3,
        perm,
        rates,
        k,
        found: FoundationState::new(),
        settled: None,
        paid: 0,
        paid_out: 0,
        spilled: 0,
        owed_total: 0,
        payments_seen: 0,
        cities: HashMap::new(),
        refusals_confirmed: 0,
        labels_pruned: Vec::new(),
    };
    let mut out = Vec::new();
    let mut last_h = 0u64;
    for (n, raw) in log.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let toks: Vec<&str> = line.split_whitespace().collect();
        let at = |e: String| format!("line {}: {e}: {raw}", n + 1);
        match toks[0] {
            "epoch_blocks" => m.epoch_blocks = num(toks.get(1), "epoch_blocks").map_err(at)?,
            "first_release_depth" => m.first_release_depth = num(toks.get(1), "first_release_depth").map_err(at)?,
            "at" => {
                let h: u64 = num(toks.get(1), "height").map_err(at)?;
                if h < last_h {
                    return Err(at(format!("height {h} is below the previous event's {last_h}")));
                }
                last_h = h;
                if m.epoch_blocks == 0 {
                    return Err(at("epoch_blocks must come first".into()));
                }
                let ev = parse_event(h, &toks[2..]).map_err(&at)?;
                m.apply(&ev).map_err(&at)?;
            },
            "refuse" => {
                if toks.get(1) != Some(&"at") {
                    return Err(at("expected `refuse at H ...`".into()));
                }
                let h: u64 = num(toks.get(2), "height").map_err(at)?;
                if h < last_h {
                    return Err(at(format!("height {h} is below the previous event's {last_h}")));
                }
                last_h = h;
                let ev = parse_event(h, &toks[3..]).map_err(&at)?;
                // Judged alone on the tip: the boundary's effects (settle, open) stand, the item's own do not. `apply` is atomic on
                // an `Err` (it works on a clone of the city), so a refusal leaves the model exactly as it found it.
                match m.apply(&ev) {
                    Ok(()) => return Err(at("the model ACCEPTS an item the node refused".into())),
                    Err(why) => {
                        m.refusals_confirmed += 1;
                        out.push(format!("refused {n} {}", why.replace('\n', " ")));
                    },
                }
            },
            "probe" => {
                let (c, h, w): (u32, u64, u64) =
                    (num(toks.get(1), "city").map_err(at)?, num(toks.get(2), "height").map_err(at)?, num(toks.get(3), "wire").map_err(at)?);
                last_h = last_h.max(h);
                out.push(format!("probe {c} {}", m.probe(c, h, w).map_err(at)?));
            },
            "end" => {
                let h: u64 = num(toks.get(1), "height").map_err(at)?;
                let epoch = m.epoch(h);
                m.settle_to(epoch).map_err(at)?;
                for (id, c) in m.cities.iter().collect::<BTreeMap<_, _>>() {
                    if c.t.demurrage_in != 0 || c.t.outflow != 0 {
                        out.push(format!("counter {id} {} {}", c.t.demurrage_in, c.t.outflow));
                    }
                }
                for (id, c) in m.cities.iter().collect::<BTreeMap<_, _>>() {
                    if c.t.encumbered_total != 0 || c.t.minted != 0 {
                        out.push(format!("treasury {id} {} {} {}", c.t.encumbered_total, c.t.disencumbered_total, c.t.minted));
                    }
                }
                for (id, c) in m.cities.iter().collect::<BTreeMap<_, _>>() {
                    for (label, r) in &c.awards {
                        out.push(format!(
                            "award {label} {id} {} {} {} {}",
                            r.award.total, r.award.progress_bps, r.award.released, r.award.settled
                        ));
                    }
                }
                let minted: u128 = m.cities.values().map(|c| c.t.minted).sum();
                out.push(format!("foundation {} {} {}", m.found.balance, phase1_math::foundation::cumulative_issuance(m.settled.unwrap_or(0)), m.paid));
                out.push(format!("spilled {}", m.spilled));
                out.push(format!("paid_out {}", m.paid_out));
                out.push(format!("owed_total {}", m.owed_total));
                out.push(format!("city_minted_total {minted}"));
                // A tombstone is held while `epoch <= expiry` (`drop_tombstones` drops it when `epoch > expiry`, in the block that prunes it or after); the per-block
                // drop budget (`MAX_PRUNE_PER_BLOCK`) is not modelled: no scenario of the harness prunes anywhere near it.
                let held: Vec<&str> = m.labels_pruned.iter().filter(|(_, ex)| epoch <= *ex).map(|(l, _)| l.as_str()).collect();
                out.push(format!("pruned {}", held.join(",")));
                out.push(format!("refusals_confirmed {}", m.refusals_confirmed));
                out.push(format!("settled_epoch {}", m.settled.map_or(-1, |s| s as i64)));
            },
            other => return Err(at(format!("unknown directive {other:?}"))),
        }
    }
    Ok(out)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let manifest = env!("CARGO_MANIFEST_DIR");
    let (mut log_path, mut perm_path, mut roster_path, mut ktable_path) = (None, format!("{manifest}/city_permutation.bin"), format!("{manifest}/../../Resources/city-zone-roster.csv"), format!("{manifest}/k_table.bin"));
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--perm" => perm_path = it.next().cloned().unwrap_or_default(),
            "--roster" => roster_path = it.next().cloned().unwrap_or_default(),
            "--ktable" => ktable_path = it.next().cloned().unwrap_or_default(),
            other => log_path = Some(other.to_string()),
        }
    }
    let Some(log_path) = log_path else {
        eprintln!("usage: mvp_replay [--perm FILE] [--roster FILE] [--ktable FILE] EVENTS.txt");
        return ExitCode::FAILURE;
    };
    let result = (|| -> Result<Vec<String>, String> {
        let log = std::fs::read_to_string(&log_path).map_err(|e| format!("{log_path}: {e}"))?;
        let perm = load_perm(&perm_path)?;
        let rates = load_rates(&std::fs::read_to_string(&roster_path).map_err(|e| format!("{roster_path}: {e}"))?)?;
        let k = KTable::from_le_bytes(&std::fs::read(&ktable_path).map_err(|e| format!("{ktable_path}: {e}"))?).map_err(|e| format!("{ktable_path}: {e}"))?;
        run(&log, perm, rates, Some(k))
    })();
    match result {
        Ok(lines) => {
            for l in lines {
                println!("{l}");
            }
            ExitCode::SUCCESS
        },
        Err(e) => {
            eprintln!("mvp_replay: {e}");
            ExitCode::FAILURE
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (Vec<u16>, Vec<u128>) {
        let m = env!("CARGO_MANIFEST_DIR");
        (
            load_perm(&format!("{m}/city_permutation.bin")).unwrap(),
            load_rates(&std::fs::read_to_string(format!("{m}/../../Resources/city-zone-roster.csv")).unwrap()).unwrap(),
        )
    }

    /// The rate reader on a CAPPED row (Story 1.24): city 4019 (Lop, CN, Z3) is 6,922 AGC a year (Story 1.26, D-843; 9,448 under D-809), not the ladder's 20,000; and an unscored one at its ladder amount (Taitung, TW).
    #[test]
    fn the_rates_are_each_citys_own_frozen_amount_capped_or_not() {
        let (_, rates) = fixture();
        assert_eq!(rates[4019], 6_922 * COIN, "a capped Chinese Z3 city");
        assert_eq!(rates[3028], 5_276 * COIN, "a capped Indian Z3 city");
        assert_eq!(rates[28413], 8_000 * COIN, "an unscored Z4 city at its ladder amount (Taitung, TW)");
        assert_eq!(rates.iter().sum::<u128>(), phase1_math::CITY_ACCRUAL_CEILING);
    }

    fn lines(out: &[String], prefix: &str) -> Vec<String> {
        out.iter().filter(|l| l.starts_with(prefix)).cloned().collect()
    }

    /// The Foundation alone: the model's epoch 0..=2 equals `FoundationState` driven by hand, and the spill lands on 300 cities each.
    #[test]
    fn the_foundation_alone_settles_every_epoch_and_credits_three_hundred_cities() {
        let (perm, rates) = fixture();
        let out = run("epoch_blocks 10\nend 25\n", perm.clone(), rates, None).unwrap();
        let mut f = FoundationState::new();
        let mut each = Vec::new();
        for e in 0..=2u64 {
            let (_, credits) = f.settle_epoch(&perm, e);
            each.push(credits[0].1);
        }
        assert_eq!(lines(&out, "foundation"), vec![format!("foundation {} {} 0", f.balance, 3_000_000 * phase1_math::COIN)]);
        assert_eq!(lines(&out, "counter").len(), 900, "three epochs x 300 distinct cities (no overlap inside the first lap)");
        assert_eq!(lines(&out, "spilled"), vec![format!("spilled {}", each.iter().sum::<u128>() * 300)]);
    }

    /// A payment adds its `owed` to the city's counter; a payment whose owed no candidate note explains is refused by the model.
    #[test]
    fn a_payment_adds_owed_and_the_candidate_note_check_has_teeth() {
        let (perm, rates) = fixture();
        let m = env!("CARGO_MANIFEST_DIR");
        let load = || KTable::from_le_bytes(&std::fs::read(format!("{m}/k_table.bin")).unwrap()).unwrap();
        let k = load();
        let amount = 8_000 * phase1_math::COIN as u64;
        let good = owed(u128::from(amount), k.k(1)) as u64;
        let ok = run(&format!("epoch_blocks 10\nat 10 payment 5 {good} 1 {amount}\nend 10\n"), perm.clone(), rates.clone(), Some(load())).unwrap();
        assert!(lines(&ok, "counter").iter().any(|l| l.starts_with(&format!("counter 5 {good} "))), "city 5's demurrage_in must be exactly the owed of the payment");
        assert_eq!(lines(&ok, "owed_total"), vec![format!("owed_total {good}")]);
        let bad = run(&format!("epoch_blocks 10\nat 10 payment 5 {} 1 {amount}\nend 10\n", good + 1), perm, rates, Some(k));
        assert!(bad.unwrap_err().contains("no candidate note"));
    }

    /// An award over the monthly cap but under `available` is refused by the cap (the model says so); within the cap it is accepted, and
    /// `probe` finds the exact boundary: the largest accepted total is accepted and one more is refused.
    #[test]
    fn the_cap_probe_is_exact_to_the_unit() {
        let (perm, rates) = fixture();
        // An uncapped Z5 city (4,000 AGC a year) at epoch 3: available = 1000 AGC, so the plain cap (D-209: 10 % of available, no floor) is 100 AGC.
        let city = (0..CITY_COUNT as u32).find(|c| rates[*c as usize] == 4_000 * COIN && !perm[..1200].contains(&(*c as u16))).unwrap();
        let head = format!("epoch_blocks 10\nprobe {city} 30 159\n");
        let out = run(&head, perm.clone(), rates.clone(), None).unwrap();
        let max: u128 = out[0].rsplit(' ').next().unwrap().parse().unwrap();
        let fee = FEE_PRICE_PER_BYTE * 159;
        assert_eq!(max + fee, 100 * phase1_math::COIN, "the plain cap (10 % of the 1,000 AGC it holds) less the fee");
        let at_max = format!("epoch_blocks 10\nat 30 award {city} {max} 8 159 a 10000\nend 30\n");
        run(&at_max, perm.clone(), rates.clone(), None).unwrap();
        let over = format!("epoch_blocks 10\nrefuse at 30 award {city} {} 8 159 a 10000\nend 30\n", max + 1);
        let out = run(&over, perm, rates, None).unwrap();
        assert_eq!(lines(&out, "refusals_confirmed"), vec!["refusals_confirmed 1"]);
        assert!(lines(&out, "refused")[0].contains("cap"), "{:?}", lines(&out, "refused"));
    }

    /// Money rules end to end: register, sync, three releases that sum to the total with no dust, and a cancellation that returns
    /// only the remainder of a half-paid award (the paid tranche stays paid).
    #[test]
    fn tranches_sum_to_the_total_and_a_cancellation_returns_only_the_remainder() {
        let (perm, rates) = fixture();
        let city = (0..CITY_COUNT as u32).find(|c| rates[*c as usize] == 4_000 * COIN && !perm[..1200].contains(&(*c as u16))).unwrap();
        let total = 20 * phase1_math::COIN + 7; // D-209: both claims fit the plain cap at epoch 2 (66.66 AGC)
        let half = 18 * phase1_math::COIN;
        let log = format!(
            "epoch_blocks 10\nfirst_release_depth 3\n\
             at 20 award {city} {total} 8 159 w 2500,5000,10000\n\
             at 20 award {city} {half} 8 159 x 5000,10000\n\
             at 21 sync w 161\n\
             at 22 sync x 161\n\
             at 30 release w 2500 67\n\
             at 31 release x 5000 67\n\
             at 40 release w 5000 67\n\
             at 41 cancel x 128\n\
             at 50 release w 10000 67\n\
             end 50\n"
        );
        let out = run(&log, perm, rates, None);
        let out = out.unwrap();
        let a: Vec<String> = lines(&out, "award w");
        assert_eq!(a, vec![format!("award w {city} {total} 10000 {total} true")], "released == total exactly, settled");
        let t = lines(&out, "treasury");
        // encumbered_total = both awards' totals; disencumbered = all of w, plus x's first tranche, plus x's remainder (cancel)
        assert_eq!(t.len(), 1);
        let f: Vec<u128> = t[0].split(' ').skip(2).map(|x| x.parse().unwrap()).collect();
        assert_eq!(f[0], total + half, "both awards encumbered their whole totals at registration");
        assert_eq!(f[1], f[0], "every unit came back: paid tranches by release, the remainder by the cancellation");
    }
}
