//! Story 1.17, re-baselined by D-806, D-808 and D-809 (Story 1.24, 2026-11-13) and by D-843 (Story 1.26, 2026-11-28: the amounts): the genesis roster, tested the same way the `k`
//! table is (`README.md`, `spec_claims.rs`'s `the_frozen_file_is_the_rule_at_every_entry`). **A failure
//! here means the committed roster is wrong, not that the test is**: the roster is the single most
//! consequential input in the project, and every city's zone and amount are fixed at genesis (D-16). Since Story 1.24
//! the amount (`agc_per_year`) is a consensus input in its own right: the chain reads it per city (D-809 item 7), and
//! this file recomputes every one of them independently from the file's own `population` and `country_iso2` and from the frozen World
//! Bank snapshot `Resources/allocation-inputs-worldbank.csv` (D-843). The recomputation here is in f64: the inputs are frozen, so a
//! deterministic recomputation that agrees with every committed amount today agrees forever; the exact (`Fraction`) gate is
//! `Resources/build_roster.py --verify`, and a city on an integer boundary is accepted within 1e-6 of it.
//!
//! The committed CSV is pulled in with `include_str!`, exactly as `k_table.bin` is pulled in with
//! `include_bytes!`: whatever is checked into git is what gets tested, with no path or working-directory
//! assumption at run time. The file's sha256 is verified by `sha256sum -c` (`Resources/verify.sh`), and
//! its canonical form (and, where the social layer's source is present, its byte-for-byte projection from that
//! source, which lives outside this repository: D-807) by `Resources/build_roster.py --verify`; the hash is also
//! cross-checked against the `.sha256` file below.

use std::collections::{BTreeMap, HashMap};

const ROSTER_CSV: &str = include_str!("../../../Resources/city-zone-roster.csv");
const ROSTER_SHA256: &str = include_str!("../../../Resources/city-zone-roster.csv.sha256");
/// D-843: the World Bank snapshot (`population`, `land_km2`, `gdp_usd`; the row `1W` is the World aggregate) and its pin.
const INPUTS_CSV: &str = include_str!("../../../Resources/allocation-inputs-worldbank.csv");
const INPUTS_SHA256: &str = include_str!("../../../Resources/allocation-inputs-worldbank.csv.sha256");

const EXPECTED_CITIES: usize = 28_414; // D-808
const EXPECTED_ANNUAL: i64 = 236_732_605; // the genesis schedule's total = CITY_ACCRUAL_CEILING (D-843, mechanisms.md §2)
/// `city_uid` = geonameid for a GeoNames town; this base + the UN city code for a UN city (D-806).
const UN_UID_BASE: i64 = 10_000_000_000;

/// `(floor REGION population, zone, ladder AGC/city/yr)`: D-809's ladder, written out here independently of the code
/// (`docs/mechanisms.md` §2 defines it; `Resources/build_roster.py` encodes it; `phase1_math` carries it, cross-checked below).
const BANDS: &[(i64, &str, i64)] = &[
    (3_000_000, "Z1", 60_000),
    (1_000_000, "Z2", 40_000),
    (300_000, "Z3", 20_000),
    (100_000, "Z4", 8_000),
    (0, "Z5", 4_000),
];

/// D-843: Rule B's MAXIMUM ceiling, 9 % of the yearly total (`CAP_NUM / CAP_DEN`), the excess not minted.
const CAP_NUM: u128 = 9;
const CAP_DEN: u128 = 100;
/// D-843 item 2 and 3: the weights, the score limit, the adjustment, the protected first 2,000,000 AGC (written out here, cross-checked against the code).
const W_LAND: f64 = 1.0 / 3.0;
const W_GDP: f64 = 2.0 / 3.0;
const SCORE_MAX: f64 = 2.0;
const PROTECTED: f64 = 2_000_000.0;

fn zone_of(population: i64) -> (&'static str, i64) {
    for &(floor, zone, amount) in BANDS {
        if population >= floor {
            return (zone, amount);
        }
    }
    unreachable!("BANDS ends at 0")
}

/// A minimal RFC-4180 line splitter: quoted fields, commas inside quotes, `""` as an
/// escaped quote. Some city names carry a literal comma, which is exactly why a naive
/// `split(',')` would silently misparse the file.
fn parse_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    cur.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                cur.push(c);
            }
        } else if c == '"' {
            in_quotes = true;
        } else if c == ',' {
            fields.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    fields.push(cur);
    fields
}

#[derive(Debug, Clone)]
struct City {
    city_index: usize,
    city_uid: i64,
    name: String,
    country_iso2: String,
    latitude: String,
    longitude: String,
    population: i64,
    zone: String,
    agc_per_year: i64,
}

fn load_roster() -> Vec<City> {
    let mut lines = ROSTER_CSV.lines();
    let header = lines.next().expect("roster has a header row");
    assert_eq!(
        header,
        "city_index,city_uid,name,country_iso2,latitude,longitude,population,zone,agc_per_year",
        "roster column order changed — D-807 set it (the lean chain file)"
    );
    lines
        .filter(|l| !l.is_empty())
        .map(|l| {
            let f = parse_csv_line(l);
            assert_eq!(f.len(), 9, "row does not have 9 fields: {l:?}");
            City {
                city_index: f[0].parse().unwrap_or_else(|_| panic!("bad city_index: {l:?}")),
                city_uid: f[1].parse().unwrap_or_else(|_| panic!("bad city_uid: {l:?}")),
                name: f[2].clone(),
                country_iso2: f[3].clone(),
                latitude: f[4].clone(),
                longitude: f[5].clone(),
                population: f[6].parse().unwrap_or_else(|_| panic!("bad population: {l:?}")),
                zone: f[7].clone(),
                agc_per_year: f[8].parse().unwrap_or_else(|_| panic!("bad mint: {l:?}")),
            }
        })
        .collect()
}

/// One country's World Bank figures (`None` where the World Bank has no value).
#[derive(Debug, Clone, Copy)]
struct Figures {
    pop: Option<f64>,
    land: Option<f64>,
    gdp: Option<f64>,
}

fn load_inputs() -> BTreeMap<String, Figures> {
    let mut lines = INPUTS_CSV.lines();
    assert_eq!(lines.next(), Some("country_iso2,population,population_year,land_km2,land_year,gdp_usd,gdp_year"), "inputs header");
    let num = |s: &str| if s.is_empty() { None } else { Some(s.parse::<f64>().unwrap_or_else(|_| panic!("bad figure {s:?}"))) };
    lines
        .filter(|l| !l.is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split(',').collect();
            assert_eq!(f.len(), 7, "inputs row {l:?}");
            (f[0].to_string(), Figures { pop: num(f[1]), land: num(f[3]), gdp: num(f[5]) })
        })
        .collect()
}

/// What `recompute_d843` finds about each country: its ladder total `S`, its score and multiplier `k` (`None` when a figure is missing),
/// its Rule B ceiling as a share of the new total, and its final amount before the floor.
#[derive(Debug, Clone)]
struct CountryResult {
    ladder: f64,
    k: Option<f64>,
    ceiling: f64,
    capped: bool,
    final_amount: f64,
}

/// **An independent recomputation of D-843** (f64) over the file and the inputs: the ladder on each row's REGION population gives a
/// country's `S`; shares `P, L, G` against the `1W` row; `score = (L/3 + 2G/3)/P`, `k = 1/2 + 1/2 min(2, score)`; `k >= 1` gives `S k`,
/// `k < 1` gives `min(S, 2,000,000) + max(0, S - 2,000,000) k`, a country missing a figure keeps `S`; Rule B's ceiling is
/// `9 % min(1, 1/2 + 1/2 L/P)` of the new total (9 % where L or P is missing), a country over it is held at it, `total = sum uncapped /
/// (1 - sum capped ceilings)`, repeated until none is over; each city then gets `ladder x final / S`. Returns each row's `(zone,
/// exact amount before the floor)` and the per-country results.
fn recompute_d843(roster: &[City]) -> (Vec<(&'static str, i64, f64)>, BTreeMap<String, CountryResult>) {
    let inputs = load_inputs();
    let world = inputs["1W"];
    let (wp, wl, wg) = (world.pop.unwrap(), world.land.unwrap(), world.gdp.unwrap());
    let ladder: Vec<(&'static str, i64)> = roster.iter().map(|c| zone_of(c.population)).collect();
    let mut base: BTreeMap<String, f64> = BTreeMap::new();
    for (c, &(_, amount)) in roster.iter().zip(&ladder) {
        *base.entry(c.country_iso2.clone()).or_default() += amount as f64;
    }
    let cap = CAP_NUM as f64 / CAP_DEN as f64;
    let mut res: BTreeMap<String, CountryResult> = BTreeMap::new();
    let mut adjusted: BTreeMap<String, f64> = BTreeMap::new();
    for (c, &s_) in &base {
        let f = inputs.get(c).copied().unwrap_or(Figures { pop: None, land: None, gdp: None });
        let (p, l, g) = (f.pop.map(|v| v / wp), f.land.map(|v| v / wl), f.gdp.map(|v| v / wg));
        let ceiling = match (p, l) {
            (Some(p), Some(l)) => cap * (0.5 + 0.5 * l / p).min(1.0),
            _ => cap,
        };
        let (k, amount) = match (p, l, g) {
            (Some(p), Some(l), Some(g)) => {
                let k = 0.5 + 0.5 * ((W_LAND * l + W_GDP * g) / p).min(SCORE_MAX);
                let a = if k >= 1.0 { s_ * k } else { s_.min(PROTECTED) + (s_ - PROTECTED).max(0.0) * k };
                (Some(k), a)
            }
            _ => (None, s_),
        };
        adjusted.insert(c.clone(), amount);
        res.insert(c.clone(), CountryResult { ladder: s_, k, ceiling, capped: false, final_amount: amount });
    }
    let total = loop {
        let capped_ceilings: f64 = res.values().filter(|r| r.capped).map(|r| r.ceiling).sum();
        assert!(capped_ceilings < 1.0, "the capped ceilings reach 100 %");
        let total: f64 = adjusted.iter().filter(|(c, _)| !res[*c].capped).map(|(_, v)| v).sum::<f64>() / (1.0 - capped_ceilings);
        let new: Vec<String> = adjusted.iter().filter(|(c, v)| !res[*c].capped && **v > res[*c].ceiling * total).map(|(c, _)| c.clone()).collect();
        if new.is_empty() {
            break total;
        }
        for c in new {
            res.get_mut(&c).unwrap().capped = true;
        }
    };
    for r in res.values_mut().filter(|r| r.capped) {
        r.final_amount = r.ceiling * total;
    }
    let out = roster
        .iter()
        .zip(&ladder)
        .map(|(c, &(zone, amount))| {
            let r = &res[&c.country_iso2];
            (zone, amount, amount as f64 * r.final_amount / r.ladder)
        })
        .collect();
    (out, res)
}

/// A committed whole-AGC amount is the floor of the exact value, within f64's noise:
/// `amount <= exact + 1e-6` and `exact < amount + 1 + 1e-6`.
fn is_floor_of(amount: i64, exact: f64) -> bool {
    amount as f64 <= exact + 1e-6 && exact < amount as f64 + 1.0 + 1e-6
}

// ─────────────────────────────────────────────────────────────────────────
// D-808: 28,414 cities. D-809: region zones. D-843: the country allotment, 236,732,605 AGC/yr
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn roster_has_exactly_28_414_rows() {
    let roster = load_roster();
    assert_eq!(roster.len(), EXPECTED_CITIES, "D-808 fixed the roster at 28,414 cities");
    assert_eq!(roster.len(), phase1_math::CITY_COUNT);
}

/// The test's own ladder and cap are the code's (`phase1_math`), which transcribes `mechanisms.md` §2.
#[test]
fn the_independent_ladder_is_the_one_the_code_carries() {
    for (z, &(floor, _, amount)) in BANDS.iter().enumerate() {
        assert_eq!(phase1_math::zone_amount(z), Some(amount as u128 * phase1_math::COIN), "Z{}", z + 1);
        if z < 4 {
            assert_eq!(phase1_math::ZONE_MIN_POPULATION[z], floor as u64, "Z{} floor", z + 1);
        }
    }
    assert_eq!((phase1_math::COUNTRY_CAP_NUM, phase1_math::COUNTRY_CAP_DEN), (CAP_NUM, CAP_DEN));
    // D-843's five constants (docs/mechanisms.md section 2), as the code carries them.
    assert_eq!(phase1_math::ALLOCATION_WEIGHT_LAND, (1, 3));
    assert_eq!(phase1_math::ALLOCATION_WEIGHT_GDP, (2, 3));
    assert_eq!(phase1_math::ALLOCATION_SCORE_MAX as f64, SCORE_MAX);
    assert_eq!(phase1_math::ALLOCATION_ADJUSTMENT, (1, 2));
    assert_eq!(phase1_math::ALLOCATION_CUT_PROTECTION as f64, PROTECTED);
    assert_eq!(
        (phase1_math::ALLOCATION_WEIGHT_LAND.0 as f64 / phase1_math::ALLOCATION_WEIGHT_LAND.1 as f64, phase1_math::ALLOCATION_WEIGHT_GDP.0 as f64 / phase1_math::ALLOCATION_WEIGHT_GDP.1 as f64),
        (W_LAND, W_GDP)
    );
}

#[test]
fn every_city_amount_is_d843_recomputed_from_the_file_and_the_inputs() {
    let roster = load_roster();
    let (expected, results) = recompute_d843(&roster);
    for (c, &(zone, _, exact)) in roster.iter().zip(&expected) {
        assert_eq!(c.zone, zone, "{} ({}): region population {} is zone {zone}, not {}", c.name, c.city_uid, c.population, c.zone);
        assert!(
            is_floor_of(c.agc_per_year, exact),
            "{} ({}, {}, {zone}): D-843 gives {exact}, whose floor is not {}",
            c.name,
            c.city_uid,
            c.country_iso2,
            c.agc_per_year
        );
        assert!(c.population > 0, "{} ({}): a region of {} people", c.name, c.city_uid, c.population);
        assert!(c.agc_per_year > 0, "{} ({}): every roster city receives something", c.name, c.city_uid);
    }
    // Capped on this roster (Rule B): China, India and the United States, and nobody else.
    let capped: Vec<&str> = results.iter().filter(|(_, r)| r.capped).map(|(c, _)| c.as_str()).collect();
    assert_eq!(capped, vec!["CN", "IN", "US"]);
}

/// D-843's worked examples (the spec's Intent, the orchestrator's exact computation): each country's five zone amounts, Z1 to Z5.
#[test]
fn the_d843_worked_examples_per_zone() {
    let roster = load_roster();
    let examples: [(&str, [i64; 5]); 8] = [
        ("CN", [20_766, 13_844, 6_922, 2_768, 1_384]),
        ("IN", [15_828, 10_552, 5_276, 2_110, 1_055]),
        ("US", [87_489, 58_326, 29_163, 11_665, 5_832]),
        ("PK", [41_588, 27_725, 13_862, 5_545, 2_772]),
        ("NG", [41_004, 27_336, 13_668, 5_467, 2_733]),
        ("DE", [90_000, 60_000, 30_000, 12_000, 6_000]),
        ("CA", [90_000, 60_000, 30_000, 12_000, 6_000]),
        ("AU", [90_000, 60_000, 30_000, 12_000, 6_000]),
    ];
    for (country, want) in examples {
        for (z, &amount) in want.iter().enumerate() {
            let zone = format!("Z{}", z + 1);
            let seen: std::collections::BTreeSet<i64> =
                roster.iter().filter(|c| c.country_iso2 == country && c.zone == zone).map(|c| c.agc_per_year).collect();
            // A country with no city in a zone has nothing to show for it; every example has at least one city in the zones it lists.
            assert!(seen.is_empty() || seen == [amount].into_iter().collect(), "{country} {zone}: {seen:?}, D-843 gives {amount}");
        }
    }
    // The countries' totals (the spec's Intent).
    let by = |cc: &str| roster.iter().filter(|c| c.country_iso2 == cc).map(|c| c.agc_per_year).sum::<i64>();
    assert_eq!((by("CN"), by("IN"), by("US")), (15_153_982, 12_022_318, 21_305_632));
}

/// Rule B: China, India and the United States are held at their ceilings (6.40 %, 5.08 %, 9.00 % before the floor), and, after the
/// floor and exactly, no country is above its own ceiling of the final total.
#[test]
fn china_india_and_the_united_states_are_held_at_their_rule_b_ceilings() {
    let roster = load_roster();
    let (_, results) = recompute_d843(&roster);
    let total: i64 = roster.iter().map(|c| c.agc_per_year).sum();
    let mut by_country: BTreeMap<&str, i64> = BTreeMap::new();
    for c in &roster {
        *by_country.entry(c.country_iso2.as_str()).or_default() += c.agc_per_year;
    }
    for (country, pct) in [("CN", 6.40), ("IN", 5.08), ("US", 9.00)] {
        let r = &results[country];
        assert!(r.capped, "{country} is capped");
        assert!((r.ceiling * 100.0 - pct).abs() < 0.005, "{country}: ceiling {} %, expected about {pct} %", r.ceiling * 100.0);
        let share = by_country[country] as f64 / total as f64;
        assert!(share <= r.ceiling && share > r.ceiling - 0.0001, "{country}: share {share} against ceiling {}", r.ceiling);
    }
    for (country, &sum) in &by_country {
        assert!(sum as u128 * CAP_DEN <= CAP_NUM * total as u128, "{country}: {sum} of {total} is above the 9 % maximum");
        let r = &results[*country];
        assert!(sum as f64 <= r.ceiling * total as f64 + 1e-6, "{country}: {sum} of {total} is above its own ceiling {}", r.ceiling);
    }
}

/// A country missing any of population, land or GDP keeps its ladder amounts (Taiwan, North Korea, Kosovo, ...).
#[test]
fn a_country_missing_a_figure_keeps_its_ladder_amounts() {
    let roster = load_roster();
    let inputs = load_inputs();
    let (_, results) = recompute_d843(&roster);
    let mut unscored = 0;
    for c in &roster {
        let f = inputs.get(c.country_iso2.as_str()).copied();
        let missing = !matches!(f, Some(Figures { pop: Some(_), land: Some(_), gdp: Some(_) }));
        if missing {
            unscored += 1;
            assert!(results[&c.country_iso2].k.is_none(), "{}: no multiplier without all three figures", c.country_iso2);
            // The ladder amount, scaled only by Rule B's factor if it is capped (none of them is: 9 % is a maximum nobody here reaches).
            assert!(!results[&c.country_iso2].capped, "{} is not capped", c.country_iso2);
            assert_eq!(c.agc_per_year, zone_of(c.population).1, "{} ({}, {}): a country missing a figure keeps its ladder amount", c.name, c.city_uid, c.country_iso2);
        }
    }
    assert!(unscored > 0, "the roster has countries with a missing figure (Taiwan among them)");
    assert!(roster.iter().any(|c| c.country_iso2 == "TW"), "Taiwan is on the roster");
}

/// A cut (k below 1) never reaches a country's first 2,000,000 AGC a year: its adjusted amount is at least `min(S, 2,000,000)`, and a
/// country with `S` at or below it is unchanged.
#[test]
fn a_cut_never_reaches_a_countrys_first_two_million() {
    let roster = load_roster();
    let (_, results) = recompute_d843(&roster);
    let mut by_country: BTreeMap<&str, i64> = BTreeMap::new();
    for c in &roster {
        *by_country.entry(c.country_iso2.as_str()).or_default() += c.agc_per_year;
    }
    let mut cut_with_protection = 0;
    for (country, r) in &results {
        let Some(k) = r.k else { continue };
        if k >= 1.0 || r.capped {
            continue;
        }
        cut_with_protection += 1;
        let floor_amount = r.ladder.min(PROTECTED);
        // The country's committed total is at least its protected part (less one AGC a city for the floor).
        let cities = roster.iter().filter(|c| &c.country_iso2 == country).count() as f64;
        assert!(by_country[country.as_str()] as f64 >= floor_amount - cities, "{country}: total {} is below its protected {floor_amount}", by_country[country.as_str()]);
        if r.ladder <= PROTECTED {
            assert_eq!(by_country[country.as_str()] as f64, r.ladder, "{country}: S {} is within the protection, so unchanged", r.ladder);
        }
    }
    assert!(cut_with_protection > 0, "some country is cut (17 are)");
}

#[test]
fn zone_counts_and_total_match_d843_exactly() {
    let roster = load_roster();
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for c in &roster {
        *counts.entry(c.zone.as_str()).or_insert(0) += 1;
    }
    let expected = [("Z1", 167), ("Z2", 899), ("Z3", 5_349), ("Z4", 9_219), ("Z5", 12_780)];
    for (zone, n) in expected {
        assert_eq!(counts.get(zone).copied().unwrap_or(0), n, "{zone} count");
    }
    let total: i64 = roster.iter().map(|c| c.agc_per_year).sum();
    assert_eq!(total, EXPECTED_ANNUAL, "the genesis schedule's annual total");
    assert_eq!(total as u128 * phase1_math::COIN, phase1_math::CITY_ACCRUAL_CEILING, "the ceiling is the genesis schedule's total (D-208)");
    // The range of a city's amount (the spec's Intent).
    let (lo, hi) = (roster.iter().map(|c| c.agc_per_year).min().unwrap(), roster.iter().map(|c| c.agc_per_year).max().unwrap());
    assert_eq!((lo, hi), (1_055, 90_000), "city amounts run from 1,055 to 90,000");
}

#[test]
fn every_row_position_is_a_valid_consensus_index_below_the_city_id_bound() {
    // Story 2.7 assigns the index by row position, so the largest index is len - 1. It must sit below
    // CITY_ID_BOUND (65,536, D-211: the circuit's u16 city), leaving room for cities a decision adds.
    let roster = load_roster();
    for (i, c) in roster.iter().enumerate() {
        assert_eq!(c.city_index, i, "{} ({}): city_index {} is not its row position", c.name, c.city_uid, c.city_index);
    }
    let max_index = roster.len() - 1;
    assert!(max_index < 65_536, "row {max_index} would be city index {max_index}, past CITY_ID_BOUND");
    assert_eq!(max_index, EXPECTED_CITIES - 1);
}

// ─────────────────────────────────────────────────────────────────────────
// D-806 (after D-19): a stable identifier and a reproducible order
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn city_uid_is_unique_and_strictly_ascending() {
    let roster = load_roster();
    let ids: Vec<i64> = roster.iter().map(|c| c.city_uid).collect();
    for w in ids.windows(2) {
        assert!(w[0] < w[1], "rows are not in strictly ascending city_uid order: {} then {}", w[0], w[1]);
    }
}

#[test]
fn city_uid_follows_the_rule() {
    // GeoNames towns keep their geonameid (all below 10^10); UN cities are 10^10 + their UN code. (A UN WUP 2025 city
    // holds at least 50,000 people, but since D-809 the `population` column is the city's REGION, which the smaller-wins
    // allocation can leave below that, so it is not checked here.)
    let roster = load_roster();
    let (mut towns, mut un) = (0, 0);
    for c in &roster {
        assert!(c.city_uid > 0, "{}: city_uid {}", c.name, c.city_uid);
        if c.city_uid >= UN_UID_BASE {
            un += 1;
            assert!(c.city_uid - UN_UID_BASE < 100_000, "{}: UN code {} out of range", c.name, c.city_uid - UN_UID_BASE);
        } else {
            towns += 1;
        }
    }
    assert_eq!(towns + un, EXPECTED_CITIES);
    assert!(un > 0 && towns > 0);
}

#[test]
fn every_row_is_unique_by_name_country_latitude_longitude() {
    // A row must be identifiable without its city_uid, so the roster does not depend on any one
    // numbering surviving (D-19's rule, kept by D-806).
    let mut seen: HashMap<(String, String, String, String), i64> = HashMap::new();
    for c in load_roster() {
        let key = (c.name.clone(), c.country_iso2.clone(), c.latitude.clone(), c.longitude.clone());
        if let Some(prev) = seen.insert(key.clone(), c.city_uid) {
            panic!("{key:?} is not unique: city_uid {prev} and {}", c.city_uid);
        }
    }
}

#[test]
fn coordinates_name_and_country_code_are_present_for_every_city() {
    // D-807: the chain file names a country by its ISO 3166-1 alpha-2 code only; continents are the social layer's.
    for c in load_roster() {
        let (lat, lon): (f64, f64) = (c.latitude.parse().unwrap(), c.longitude.parse().unwrap());
        assert!((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon), "{}: coordinates out of range", c.city_uid);
        assert!(!c.name.is_empty(), "{} has an empty name", c.city_uid);
        assert!(
            c.country_iso2.len() == 2 && c.country_iso2.bytes().all(|b| b.is_ascii_uppercase()),
            "{}: country_iso2 {:?} is not two capital letters",
            c.city_uid,
            c.country_iso2
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// D-16, D-809: a region population exactly on a band floor belongs to the HIGHER zone, never reclassified
// ─────────────────────────────────────────────────────────────────────────

/// The ladder itself, on synthetic populations at and around every floor (the roster need not hold one exactly on a floor).
#[test]
fn the_ladder_puts_a_population_on_a_floor_in_the_higher_zone_and_one_below_in_the_lower() {
    let cases = [
        (99_999, "Z5"),
        (100_000, "Z4"),
        (299_999, "Z4"),
        (300_000, "Z3"),
        (999_999, "Z3"),
        (1_000_000, "Z2"),
        (2_999_999, "Z2"),
        (3_000_000, "Z1"),
        (1, "Z5"),
        (1_000_000_000, "Z1"),
    ];
    for (population, zone) in cases {
        assert_eq!(zone_of(population).0, zone, "region population {population}");
    }
}

#[test]
fn a_population_on_a_band_floor_is_in_the_higher_zone() {
    let mut on_floor = 0;
    for c in load_roster() {
        for &(floor, zone, _) in &BANDS[..4] {
            if c.population == floor {
                on_floor += 1;
                assert_eq!(c.zone, zone, "{} ({}) has exactly {floor} people and must be {zone}", c.name, c.city_uid);
            }
        }
    }
    // The rule is what is tested; the count is informational and may be zero.
    let _ = on_floor;
}

// ─────────────────────────────────────────────────────────────────────────
// The committed hash is the file's
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn the_sha256_file_names_the_roster() {
    let mut parts = ROSTER_SHA256.split_whitespace();
    let digest = parts.next().expect("a digest");
    assert_eq!(digest.len(), 64, "a sha256 hex digest");
    assert_eq!(parts.next(), Some("city-zone-roster.csv"));
    // Story 1.26 (D-843); it was 977b2e9a59358e6e51f05eae28097748b31bb0e831adbee9a6ff70ff90e160ff (Story 1.24: D-808, D-809) and
    // bbe5d4e4f12d6c7a5f569d5ad9a49218e40958e284097fe4929626eeca7e3152 before (D-806's 28,536 rows).
    assert_eq!(digest, "2e68c4d92a180771ba1e966f20e78688bf5b3e135184b0c2d5143fd34bf1b698", "D-843's roster");
}

/// D-843: the inputs file is the frozen snapshot its `.sha256` names (and the sha256 the genesis manifest carries).
#[test]
fn the_allocation_inputs_file_matches_its_sha256() {
    use sha2::{Digest, Sha256};
    let mut parts = INPUTS_SHA256.split_whitespace();
    let digest = parts.next().expect("a digest");
    assert_eq!(parts.next(), Some("allocation-inputs-worldbank.csv"));
    let got: String = Sha256::digest(INPUTS_CSV.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(got, digest, "the inputs file hashes to its pin");
    assert_eq!(digest, "f2cc0b0db1fb6ea89bceabefab1acc97c7d2d897566c7ec8d3df00e6517e6a19", "D-843's World Bank snapshot");
}
