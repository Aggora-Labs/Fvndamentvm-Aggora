//! Story 10.7 (D-208, D-211): prints each named city's ENTITLEMENT at an epoch, under a Foundation term decision, by
//! `phase1_math::entitlement` (the one copy of the rule), as one JSON line.
//!
//! ```
//! cargo run --release --bin term_schedule -- --boundary 300 --decision decision.csv --epoch 305 --cities 0,12,28414
//! ```
//!
//! `decision.csv` is the file `agc_pay term-decide` reads: `rate,<city>,<annual amount>`, `add,<city>,<zone 0-4>,<annual amount>,<key>` and
//! `remove,<city>,<reason code>,<reason>` (`#` comments and blank lines allowed). An EMPTY file is "no decision": the genesis schedule.
//! `--skip-removals a,b` lists removals the chain SKIPPED (an encumbered city is not removed, `mechanisms.md` §3 item 8); the others apply.
//! Each roster city's genesis rate is its own frozen `agc_per_year` (whole AGC) from `Resources/city-zone-roster.csv` (`--roster`, default
//! beside this crate; Story 1.24, D-809 item 7: it was the zone's ladder amount).
//!
//! The Story 10.7 private-network harness (`testnet/scripts/agc_live.py term-boundary`) checks what the nodes report against this output. It
//! must not keep a copy of the rule (NFR4): this crate is the one copy. Only ONE boundary's decision is modelled per call.

use phase1_math::{entitlement, zone_amount, TermSchedule, ANNUAL_DEPOSIT, CITY_COUNT, COIN, DECISION_TERM_EPOCHS};
use std::collections::{BTreeMap, BTreeSet};
use std::process::ExitCode;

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

/// Every roster city's genesis rate in base units a year (`agc_per_year × COIN`), in file order (the city id is the row index).
fn load_rates(csv: &str) -> Result<Vec<u128>, String> {
    let mut lines = csv.lines().filter(|l| !l.trim().is_empty());
    let header = csv_fields(lines.next().ok_or("empty roster")?);
    let col = header.iter().position(|h| h == "agc_per_year").ok_or("the roster has no agc_per_year column")?;
    let rates: Vec<u128> = lines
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

#[derive(Default)]
struct Decision {
    rates: BTreeMap<u32, u128>,
    adds: BTreeMap<u32, (usize, u128)>,
    removals: BTreeSet<u32>,
}

fn parse_decision(text: &str) -> Result<Decision, String> {
    let mut d = Decision::default();
    for (i, raw) in text.lines().enumerate() {
        let t = raw.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let bad = |what: &str| format!("line {}: {what}: {t:?}", i + 1);
        // `remove`'s reason is the rest of the line and may hold commas; `add` is exactly five fields.
        let f: Vec<&str> = t.splitn(5, ',').map(str::trim).collect();
        let num = |k: usize, what: &str| -> Result<u128, String> { f.get(k).and_then(|x| x.parse().ok()).ok_or_else(|| bad(what)) };
        let city = u32::try_from(num(1, "needs a city")?).map_err(|_| bad("city too large"))?;
        match f[0] {
            "rate" => {
                if f.len() != 3 {
                    return Err(bad("rate takes a city and an amount only"));
                }
                d.rates.insert(city, num(2, "rate needs an amount")?);
            },
            "add" => {
                if f.len() != 5 || f[4].is_empty() {
                    return Err(bad("add needs <city>,<zone>,<amount>,<key>"));
                }
                let zone = usize::try_from(num(2, "add needs a zone")?).map_err(|_| bad("zone"))?;
                if zone >= ANNUAL_DEPOSIT.len() {
                    return Err(bad("add's zone is 0 to 4"));
                }
                d.adds.insert(city, (zone, num(3, "add needs an amount")?));
            },
            "remove" => {
                num(2, "remove needs a reason code")?;
                if f.len() < 4 || f[3].is_empty() {
                    return Err(bad("remove needs a reason code and a public reason"));
                }
                d.removals.insert(city);
            },
            _ => return Err(bad("a line starts with rate, add or remove")),
        }
    }
    Ok(d)
}

/// The entitlement of `city` at `epoch` under `d` (one boundary), by the model's `entitlement`, and the city's genesis annual rate: a
/// roster city's own frozen amount; for an ADDED city (which has none: its undecided terms accrue zero) its display zone's ladder amount,
/// as before Story 1.24.
fn entitlement_of(d: &Decision, rates: &[u128], boundary: u32, epoch: u32, city: u32, skip: &BTreeSet<u32>) -> Result<(u128, u128), String> {
    let term = boundary / DECISION_TERM_EPOCHS;
    let (rate, shown, schedule, admission) = if let Some(&(zone, amount)) = d.adds.get(&city) {
        (0, zone_amount(zone).unwrap_or(0), TermSchedule::added(vec![(term, amount)])?, boundary)
    } else {
        let rate = *rates.get(city as usize).ok_or_else(|| format!("city {city} is neither on the roster nor added by the decision"))?;
        let s = match d.rates.get(&city) {
            Some(&a) => TermSchedule::new(vec![(term, a)])?,
            None => TermSchedule::empty(),
        };
        (rate, rate, s, 0)
    };
    let schedule = if d.removals.contains(&city) && !skip.contains(&city) { schedule.with_removed(Some(boundary)) } else { schedule };
    let e = entitlement(rate, &schedule, epoch, admission)?;
    Ok((e, shown))
}

fn run(args: &[String]) -> Result<String, String> {
    let manifest = env!("CARGO_MANIFEST_DIR");
    let (mut roster, mut decision, mut boundary, mut epoch, mut cities, mut skip) =
        (format!("{manifest}/../../Resources/city-zone-roster.csv"), None, None, None, None::<Vec<u32>>, BTreeSet::<u32>::new());
    let mut it = args.iter();
    let parse_list = |v: &str| -> Result<Vec<u32>, String> { v.split(',').filter(|x| !x.is_empty()).map(|x| x.trim().parse::<u32>().map_err(|e| format!("{x:?}: {e}"))).collect() };
    while let Some(a) = it.next() {
        let v = it.next().ok_or_else(|| format!("{a} needs a value"))?;
        match a.as_str() {
            "--roster" => roster = v.clone(),
            "--decision" => decision = Some(v.clone()),
            "--boundary" => boundary = Some(v.parse::<u32>().map_err(|e| e.to_string())?),
            "--epoch" => epoch = Some(v.parse::<u32>().map_err(|e| e.to_string())?),
            "--cities" => {
                if cities.is_some() {
                    return Err("--cities was given twice".into());
                }
                let list = parse_list(v)?;
                if list.is_empty() {
                    return Err("--cities names no city".into());
                }
                cities = Some(list);
            },
            "--skip-removals" => skip = parse_list(v)?.into_iter().collect(),
            other => return Err(format!("unknown option {other}")),
        }
    }
    let boundary = boundary.ok_or("--boundary is required")?;
    let epoch = epoch.ok_or("--epoch is required")?;
    let cities = cities.ok_or("--cities is required")?;
    if boundary == 0 || boundary % DECISION_TERM_EPOCHS != 0 {
        return Err(format!("--boundary {boundary} is not a positive multiple of {DECISION_TERM_EPOCHS}"));
    }
    let rates = load_rates(&std::fs::read_to_string(&roster).map_err(|e| format!("{roster}: {e}"))?)?;
    let d = match decision {
        Some(p) => parse_decision(&std::fs::read_to_string(&p).map_err(|e| format!("{p}: {e}"))?)?,
        None => Decision::default(),
    };
    let mut rows = Vec::new();
    for c in cities {
        let (e, g) = entitlement_of(&d, &rates, boundary, epoch, c, &skip)?;
        rows.push(format!("\"{c}\":{{\"entitlement\":\"{e}\",\"genesis_annual\":\"{g}\"}}"));
    }
    Ok(format!("{{\"epoch\":{epoch},\"boundary\":{boundary},\"cities\":{{{}}}}}", rows.join(",")))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(line) => {
            println!("{line}");
            ExitCode::SUCCESS
        },
        Err(e) => {
            eprintln!("term_schedule: {e}");
            ExitCode::FAILURE
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CSV: &str = "# a decision\nrate,3,1000000000\nadd,28414,2,5000000000,00\nremove,9,3,dormant, for the whole term\n";

    /// Synthetic per-city rates: the ladder amounts in turn (Story 1.24: the rule reads a rate, whatever its source).
    fn rates() -> Vec<u128> {
        (0..CITY_COUNT).map(|c| ANNUAL_DEPOSIT[c % 5]).collect()
    }

    fn direct(rate: u128, s: &TermSchedule, epoch: u32, adm: u32) -> u128 {
        entitlement(rate, s, epoch, adm).unwrap()
    }

    #[test]
    fn the_rule_over_an_inline_decision_equals_direct_entitlement_calls() {
        let d = parse_decision(CSV).unwrap();
        let (z, none) = (rates(), BTreeSet::new());
        let epoch = 305;
        let get = |c| entitlement_of(&d, &z, 300, epoch, c, &none).unwrap().0;
        // a re-rated city, a removed city (frozen at the boundary), an added city (admitted at the boundary), a control
        assert_eq!(get(3), direct(z[3], &TermSchedule::new(vec![(1, 1_000_000_000)]).unwrap(), epoch, 0));
        assert_eq!(get(9), direct(z[9], &TermSchedule::empty().with_removed(Some(300)), epoch, 0));
        assert_eq!(get(9), direct(z[9], &TermSchedule::empty(), 300, 0), "frozen at the removal epoch");
        assert_ne!(get(9), direct(z[9], &TermSchedule::empty(), epoch, 0));
        assert_eq!(get(28414), direct(0, &TermSchedule::added(vec![(1, 5_000_000_000)]).unwrap(), epoch, 300), "an added city has no genesis rate");
        assert_eq!(entitlement_of(&d, &z, 300, epoch, 28414, &none).unwrap().1, zone_amount(2).unwrap(), "shown at its display zone");
        assert_eq!(get(7), direct(z[7], &TermSchedule::empty(), epoch, 0));
    }

    /// The rate reader on a CAPPED row (Story 1.24): city 4019 (Lop, CN, Z3) is 6,922 AGC a year (Story 1.26, D-843; 9,448 under D-809), and that is what an undecided term accrues.
    #[test]
    fn the_roster_rates_are_each_citys_own_frozen_amount_capped_or_not() {
        let m = env!("CARGO_MANIFEST_DIR");
        let rates = load_rates(&std::fs::read_to_string(format!("{m}/../../Resources/city-zone-roster.csv")).unwrap()).unwrap();
        assert_eq!(rates[4019], 6_922 * COIN, "a capped Chinese Z3 city");
        assert_eq!(rates[28413], 8_000 * COIN, "an unscored Z4 city at its ladder amount (Taitung, TW)");
        let none = BTreeSet::new();
        let (e, g) = entitlement_of(&Decision::default(), &rates, 300, 301, 4019, &none).unwrap();
        assert_eq!((e, g), (301 * 6_922 * COIN / 12, 6_922 * COIN));
    }

    #[test]
    fn a_skipped_removal_is_not_frozen() {
        let d = parse_decision(CSV).unwrap();
        let z = rates();
        let skip: BTreeSet<u32> = [9].into_iter().collect();
        assert_eq!(entitlement_of(&d, &z, 300, 305, 9, &skip).unwrap().0, direct(z[9], &TermSchedule::empty(), 305, 0));
    }

    #[test]
    fn a_remove_reason_may_hold_commas() {
        assert!(parse_decision(CSV).unwrap().removals.contains(&9));
    }

    #[test]
    fn malformed_lines_are_refused() {
        for bad in ["add,28414,5,100,00", "add,28414,1,100", "add,28414,1,100,", "remove,9", "remove,9,3", "remove,9,3,", "remove,9,x,why", "rate,1", "rate,1,2,3", "frob,1,2"] {
            assert!(parse_decision(bad).is_err(), "{bad:?} must be refused");
        }
    }

    #[test]
    fn the_cities_flag_must_be_given_once_and_name_a_city() {
        let base = |extra: &[&str]| -> Vec<String> {
            ["--boundary", "300", "--epoch", "5"].iter().chain(extra.iter()).map(|x| x.to_string()).collect()
        };
        assert!(run(&base(&["--cities", "1"])).is_ok());
        assert!(run(&base(&["--cities", "1", "--cities", "2"])).unwrap_err().contains("twice"));
        assert!(run(&base(&["--cities", ""])).unwrap_err().contains("no city"));
        assert!(run(&base(&["--cities", ","])).unwrap_err().contains("no city"));
        assert!(run(&base(&[])).unwrap_err().contains("--cities is required"));
    }
}
