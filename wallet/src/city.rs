//! Story 3.5: choosing a city. The frozen roster, its integrity check, lookup, and the rule for which city a spend uses.
//!
//! * The roster is `Resources/city-zone-roster.csv` (D-808, D-809, built by `Resources/build_roster.py`): the committed, hashed
//!   file whose **row position is the consensus city index** (Story 2.7, its `city_index` column since D-807), in ascending
//!   `city_uid` order. Country names come from the wallet's own `countries.csv` (the chain file carries only the ISO code).
//! * The file is compiled in and checked against [`ROSTER_SHA256`] before any city is offered. A roster whose hash
//!   differs yields an error and no [`Roster`] value, so there is nothing to offer (H-3 and FR22).
//! * Q-C7 is closed (D-49): one wallet default, overridable per spend. [`resolve`] is the one place that rule lives.
//!   Story 3.3a's send surface ([`crate::send::PaymentRequest::city`], [`crate::value::preview`]) takes the index it
//!   returns; there is no send command yet, and Story 3.3b's is the caller that passes `store.default_city()` and the
//!   user's optional override through it.
//! * D-16: a zone is fixed forever, so this module has no way to change or report one.
//!
//! Nothing here touches the network. Presentation is plain text, replaceable.
use phase1_math::CITY_COUNT;
use sha2::{Digest, Sha256};

/// Genesis constant: `Resources/city-zone-roster.csv.sha256` and `docs/design.md` section 5.1.
/// Story 1.26 (D-843): it was `977b2e9a59358e6e51f05eae28097748b31bb0e831adbee9a6ff70ff90e160ff` (Story 1.24); before that `bbe5d4e4f12d6c7a5f569d5ad9a49218e40958e284097fe4929626eeca7e3152` (D-806's 28,536 rows).
pub const ROSTER_SHA256: &str = "2e68c4d92a180771ba1e966f20e78688bf5b3e135184b0c2d5143fd34bf1b698";
static ROSTER_CSV: &[u8] = include_bytes!("../../Resources/city-zone-roster.csv");
const HEADER: &str = "city_index,city_uid,name,country_iso2,latitude,longitude,population,zone,agc_per_year";
/// D-807: the chain roster carries only `country_iso2`; the name a person reads is the wallet's own display table (210
/// countries, `country_iso2,country`). Not consensus: a wrong name here mislabels, it never changes a spend.
static COUNTRIES_CSV: &str = include_str!("countries.csv");

/// wallet-ux 5.2 step 2, shown every time a default is set or changed.
pub const LINKABILITY_WARNING: &str = "The city you choose is public on every payment you make that owes something, and so is the amount you contribute. That amount depends on the coin's value and its age, so it narrows both, though the age itself is not published. Anyone can see that those payments chose the same city, and so can link them. If you always choose the same city, you can be followed by that choice. Choosing a different city for some payments protects you more, and gives less to the city you care about. It is your choice, and you can change it at any time.";
/// wallet-ux 5.2 step 4 (Story 22.8, DW-2138): what a payment makes public and what it does not, printed once by `send` after the city line.
pub const PUBLIC_FIELDS_LINE: &str = "Public on this payment: the city and the amount routed to it (owed). Not public: who paid whom, the amounts paid, or the exact age of your coin (an owed of 0 does say the coin was received this epoch).";
/// Story 22.8: said by `send` after the city line: the chosen city is published for what the payment owes, and a note that owes nothing publishes a drawn one.
pub const DRAWN_UNLESS_OWED_NOTE: &str = "That city is published for what the payment owes. If the note it spends owes nothing (a note received this epoch), no city is credited, so a city drawn at random from the cities live now is published instead. Pass --publish-my-city to publish yours anyway.";
/// Story 22.8: the same place, with `--publish-my-city`.
pub const PUBLISHED_ANYWAY_NOTE: &str = "--publish-my-city: the city above is published even when the note this payment spends owes nothing.";
/// Story 22.8: what a built payment's bytes carry, one `(city, owed)` per input, in the wire's order. `send` prints it after the build. It states what was BUILT, never
/// that any node took it.
pub fn published_line(published: &[(u32, u64)]) -> String {
    let each: Vec<String> = published.iter().map(|(city, owed)| format!("city {city} with owed {owed}")).collect();
    format!("Built into this payment: {}.", each.join(" and "))
}
/// wallet-ux 5.2 step 3, for a city in the smallest-population zone.
pub const SMALL_CITY_WARNING: &str = "This is a small place, so a payment that names it may stand out. It may be easier to link to you.";
/// wallet-ux 5.3, the short form on a per-spend override.
pub const OVERRIDE_WARNING: &str = "The city is public, and linkable to other payments that choose the same city.";
/// wallet-ux 5.2 step 4.
pub const NO_CITY_MESSAGE: &str = "Choose a city for this payment first. Nothing was spent.";
/// wallet-ux 5.2 step 5.
pub const ZONE_FIXED: &str = "A city's zone was fixed when AGC began and can never change.";
/// wallet-ux 5.2 step 6.
pub const CHANGE_NOTE: &str = "Changing the default affects future spends only. Value already counted toward the old city stays with it.";

/// The smallest-population zone: `ZONE_DEPOSIT[5]`, defined in `docs/mechanisms.md` section 2 (the one definition site).
const SMALLEST_ZONE: &str = "Z5";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CityError {
    #[error("the city roster does not match its genesis hash (expected {expected}, found {found}); no city is offered")]
    RosterHashMismatch { expected: String, found: String },
    #[error("the city roster is malformed ({0}); no city is offered")]
    RosterMalformed(String),
    /// H-3. The circuit enforces it too; the wallet never builds a spend that would fail it.
    #[error("city {0} is not on the roster (it must be below {CITY_COUNT})")]
    NotOnRoster(u32),
    #[error("no city on the roster is named {0:?}")]
    UnknownName(String),
    #[error("{count} cities on the roster match {name:?}; choose one by its index")]
    Ambiguous { name: String, count: usize },
    #[error("{NO_CITY_MESSAGE}")]
    NoCityChosen,
    /// Story 10.6 (D-211): a node says the Foundation removed the city, and the chain refuses a spend that names it. Nothing was spent. It is the
    /// node's claim (Story 21.5), and the sentence begins by saying so; the CLI words it with the node's address (`term::spend_verdict`, `words::default_city_removed`).
    #[error("{}", crate::words::city_error_removed(*city, *removed_epoch, *in_force))]
    Removed { city: u32, removed_epoch: u32, in_force: bool },
}

/// H-3: `city < CITY_COUNT` (28,414, D-808). Needs no roster, so a spend can be refused even when the roster file cannot be trusted.
pub fn check_index(city: u32) -> Result<u32, CityError> {
    if (city as usize) < CITY_COUNT {
        Ok(city)
    } else {
        Err(CityError::NotOnRoster(city))
    }
}

/// One roster row. `index` is the consensus city index (row position).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct City {
    pub index: u32,
    pub city_uid: u64,
    pub name: String,
    /// The country's name, from the wallet's display table.
    pub country: String,
    /// The roster's two-letter code (ISO 3166-1 alpha-2).
    pub country_iso2: String,
    pub population: u64,
    /// "Z1" .. "Z5". Read-only (D-16).
    pub zone: String,
}

impl City {
    pub fn is_smallest_zone(&self) -> bool {
        self.zone == SMALLEST_ZONE
    }

    /// What the picker shows: the city and its zone as a fact.
    pub fn describe(&self) -> String {
        format!("{} ({}), zone {}, index {}", self.name, self.country, self.zone, self.index)
    }

    /// The warnings to show when this city is set as the default. `replacing` is whether an earlier default existed:
    /// the future-spends-only note (wallet-ux 5.2 step 6) is about changing one, so a first choice does not get it.
    pub fn default_warnings(&self, replacing: bool) -> Vec<&'static str> {
        let mut w = vec![LINKABILITY_WARNING];
        if self.is_smallest_zone() {
            w.push(SMALL_CITY_WARNING);
        }
        if replacing {
            w.push(CHANGE_NOTE);
        }
        w
    }
}

/// The verified roster. Only constructible from bytes whose sha256 is the expected one.
pub struct Roster {
    cities: Vec<City>,
}

fn csv_line(line: &str) -> Vec<String> {
    let (mut out, mut cur, mut q) = (Vec::new(), String::new(), false);
    let mut it = line.chars().peekable();
    while let Some(c) = it.next() {
        match (q, c) {
            (true, '"') if it.peek() == Some(&'"') => {
                cur.push('"');
                it.next();
            }
            (true, '"') => q = false,
            (false, '"') => q = true,
            (false, ',') => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

fn lower(s: &str) -> String {
    s.to_lowercase()
}

impl Roster {
    /// The roster compiled into this wallet, checked against the genesis constant.
    pub fn embedded() -> Result<Roster, CityError> {
        Roster::from_bytes(ROSTER_CSV, ROSTER_SHA256)
    }

    /// `expected_sha256` is a parameter so tests can show the refusal; production callers use [`Roster::embedded`].
    pub fn from_bytes(bytes: &[u8], expected_sha256: &str) -> Result<Roster, CityError> {
        let found: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
        if !found.eq_ignore_ascii_case(expected_sha256) {
            return Err(CityError::RosterHashMismatch { expected: expected_sha256.to_string(), found });
        }
        let text = std::str::from_utf8(bytes).map_err(|e| CityError::RosterMalformed(e.to_string()))?;
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return Err(CityError::RosterMalformed("unexpected header".into()));
        }
        let countries: std::collections::HashMap<&str, &str> =
            COUNTRIES_CSV.lines().skip(1).filter_map(|l| l.split_once(',')).collect();
        let mut cities = Vec::with_capacity(CITY_COUNT);
        for l in lines.filter(|l| !l.is_empty()) {
            let f = csv_line(l);
            let bad = |what: &str| CityError::RosterMalformed(format!("{what} in {l:?}"));
            if f.len() != 9 {
                return Err(bad("wrong field count"));
            }
            // Story 1.24: numeric fields are ASCII digits only (Rust's integer parse would accept a leading '+'); the amount must be one too.
            for (i, what) in [(0, "city_index"), (1, "city_uid"), (6, "population"), (8, "agc_per_year")] {
                if f[i].is_empty() || !f[i].bytes().all(|b| b.is_ascii_digit()) {
                    return Err(bad(&format!("bad {what}")));
                }
            }
            let index = u32::try_from(cities.len()).map_err(|_| bad("too many rows"))?;
            if f[0].parse::<u32>().ok() != Some(index) {
                return Err(bad("city_index is not the row position"));
            }
            let country = countries.get(f[3].as_str()).ok_or_else(|| bad("country code with no name"))?;
            cities.push(City {
                index,
                city_uid: f[1].parse().map_err(|_| bad("bad city_uid"))?,
                name: f[2].clone(),
                country: (*country).to_string(),
                country_iso2: f[3].clone(),
                population: f[6].parse().map_err(|_| bad("bad population"))?,
                zone: f[7].clone(),
            });
        }
        if cities.len() != CITY_COUNT {
            return Err(CityError::RosterMalformed(format!("{} rows, expected {CITY_COUNT}", cities.len())));
        }
        Ok(Roster { cities })
    }

    pub fn len(&self) -> usize {
        self.cities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cities.is_empty()
    }

    /// The city at a consensus index; refuses an index at or above `CITY_COUNT`, 28,414 (D-808; H-3).
    pub fn get(&self, index: u32) -> Result<&City, CityError> {
        check_index(index)?;
        self.cities.get(index as usize).ok_or(CityError::NotOnRoster(index))
    }

    /// Case-insensitive substring match on the city name or the country, largest city first. Only roster rows come
    /// back, so a name that is not on the roster yields an empty list and nothing to select.
    pub fn search(&self, query: &str) -> Vec<&City> {
        let q = lower(query.trim());
        if q.is_empty() {
            return Vec::new();
        }
        let mut hits: Vec<&City> = self
            .cities
            .iter()
            .filter(|c| lower(&c.name).contains(&q) || lower(&c.country).contains(&q))
            .collect();
        hits.sort_by(|a, b| b.population.cmp(&a.population).then(a.index.cmp(&b.index)));
        hits
    }

    /// Every row whose name is exactly `name` (case-insensitive), optionally narrowed by country. What an ambiguous
    /// [`Roster::resolve_name`] lists for the user to choose from by index.
    pub fn named(&self, name: &str, country: Option<&str>) -> Vec<&City> {
        let n = lower(name.trim());
        self.cities
            .iter()
            .filter(|c| {
                lower(&c.name) == n &&
                    country.map_or(true, |k| {
                        let k = lower(k.trim());
                        lower(&c.country) == k || lower(&c.country_iso2) == k
                    })
            })
            .collect()
    }

    /// Resolves an exact name (case-insensitive), optionally narrowed by country, to its roster index. Never guesses:
    /// an unknown name is an error and an ambiguous one asks for the index.
    pub fn resolve_name(&self, name: &str, country: Option<&str>) -> Result<u32, CityError> {
        let hits = self.named(name, country);
        match hits.as_slice() {
            [] => Err(CityError::UnknownName(name.to_string())),
            [c] => Ok(c.index),
            more => Err(CityError::Ambiguous { name: name.to_string(), count: more.len() }),
        }
    }
}

/// Where a spend's city came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The wallet-level default (D-49). The linkability warning fires.
    Default,
    /// The user chose a different city for this one spend. The default is untouched.
    Override,
}

/// The city one spend will use, and what the user must be told about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen {
    pub city: u32,
    pub source: Source,
}

impl Chosen {
    /// The warning to show with this choice: the full one when the default is used (D-49), the short one on an override.
    pub fn warning(&self) -> &'static str {
        match self.source {
            Source::Default => LINKABILITY_WARNING,
            Source::Override => OVERRIDE_WARNING,
        }
    }
}

/// The per-spend rule (Q-C7, D-49): the override if given, else the default, else refuse. Never picks a city on a
/// heuristic (wallet-ux 5.2 step 4). The index is bound-checked against the genesis roster (H-3) either way, so a spend
/// to a city past `CITY_COUNT` (28,414, D-808) is never built; the circuit's own bound is wider (`CITY_ID_BOUND`, 65,536, D-211). `Chosen::city` is what goes into `PaymentRequest::city` and
/// `value::preview`; the send command (Story 3.3b) calls this with `store.default_city()`.
pub fn resolve(default: Option<u32>, override_city: Option<u32>) -> Result<Chosen, CityError> {
    match (override_city, default) {
        (Some(c), _) => Ok(Chosen { city: check_index(c)?, source: Source::Override }),
        (None, Some(c)) => Ok(Chosen { city: check_index(c)?, source: Source::Default }),
        (None, None) => Err(CityError::NoCityChosen),
    }
}
