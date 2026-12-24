# `Resources/` — the genesis roster the chain reads, and the city key tables

⭐ **D-807 (founder, 2026-11-13): this directory holds only what the chain needs about a city.** Everything else about the
cities (where each city's boundary runs, the places merged into it, the 30 km bands, the review that made the list, the
UN, GeoNames and World Bank working files) belongs to the social layer, aggora.org, and lives **outside this repository**,
in `the social-layer data repository`, its own repository (pushed to the PRIVATE `aggora-social-layer`).
⛔ **None of it goes into this repository or its GitHub.** `.gitignore`
refuses the old paths here in case a program writes one back.

## The genesis roster — frozen, committed, hashed (D-806, D-807, D-808, D-809, D-16)

**28,414 cities** (D-808): every UN World Urbanization Prospects 2025 city (Degree of Urbanisation, ≥ 50,000) plus every
GeoNames place over 15,000 that is not part of one, reviewed country by country, after D-808's resolution of duplicates and conflicts (122 absorbs from D-806's 28,536). It replaced D-9's 34,100-city roster.

⭐ **D-808 and D-809 (founder, 2026-11-13) landed with Story 1.24; D-843 (founder, 2026-11-28) re-allotted every amount with Story 1.26.** Since then `population` is the city's REGION population (its own area plus its 30 km band), `zone` is its D-809 zone on that population, and `agc_per_year` is its D-843 amount (the zone's ladder amount multiplied by its country's factor from population, land and GDP, with Rule B's ceiling, rounded down to whole AGC). `agc_per_year` is a consensus input: the chain reads each city's own amount, never the zone's. The columns sum to 236,732,605 AGC a year (`CITY_ACCRUAL_CEILING`). `build_roster.py --verify` recomputes every zone and every amount from the file and `allocation-inputs-worldbank.csv` alone, in exact `Fraction` arithmetic. The ladder, the allocation rule, its inputs, the cap and the ceiling are defined in `docs/mechanisms.md` §2.

| file | role |
|---|---|
| `city-zone-roster.csv` | **The genesis roster.** One row per city: `city_index,city_uid,name,country_iso2,latitude,longitude,population,zone,agc_per_year`. `city_index` is the row position and the city's consensus id; rows are in ascending `city_uid` (a town's geonameid, or 10¹⁰ + a UN city's code). sha256 in `city-zone-roster.csv.sha256`. Its bytes also seed the Foundation's permutation (`mechanisms.md` §6.4). |
| `allocation-inputs-worldbank.csv` | **D-843's inputs, frozen**: the World Bank's population (`SP.POP.TOTL`), land area (`AG.LND.TOTL.K2`) and GDP in current US dollars (`NY.GDP.MKTP.CD`) per country, the most recent non-empty value (database update 2026-11-11, downloaded 2026-11-28); the row `1W` is the World aggregate. sha256 `f2cc0b0d…` in `allocation-inputs-worldbank.csv.sha256`, carried by the genesis manifest. Public country statistics, not city data (D-807 is unchanged); the raw JSON files are in the social layer's `roster-2026-11/inputs/`. |
| `build_roster.py` | **States the whole rule and checks it.** `--verify` needs nothing but this directory: header, row rules, zone and amount against the population and the inputs file (each pinned by its sha256), totals, canonical bytes and the sha256 pin. On the machine that holds the social layer it also re-projects the file from `aggora-social-layer/roster-2026-11/city-roster.csv` and requires the same bytes; elsewhere (CI, a fresh clone) that leg prints SKIPPED. Without `--verify` it writes the file from that source. |
| `city-signing-keys.bin`, `city-signing-keys-localnet.bin` | One HYBRID key per city (28,414 × 64 B = 1,818,496 B, row `i` = `ed25519_pk ‖ slh_pk`, Story 23.3, D-844, `mechanisms.md` §1.5): the placeholder set (no secret exists: the SLH-DSA half is `SHA-256("AGC/v1/placeholder-city-slh" ‖ i as u32 LE)`) and the LocalNet set (both halves' secrets published, `SK.seed ‖ SK.prf ‖ PK.seed` the first 48 bytes of `SHA-512("AGC/v1/localnet-city-slh" ‖ i as u32 LE)`). Rebuilt by `build_placeholder_city_keys.py` (about 2 minutes, Python) and `build_localnet_city_keys.py` (about 5 minutes on 8 cores: 28,414 SLH-DSA key generations, run by the Rust example `reference/phase1-math/examples/localnet_city_slh_keys.rs`). Each takes `--verify`; the LocalNet one takes `--verify --full` to rebuild every SLH-DSA half too. |
| `city-signing-keys-testnet.bin`, `city-signing-keys-testnet.bin.sha256` | **TestNet's own city key table** (Story 6.7a, D-921 (c)): TODAY a byte copy of `city-signing-keys.bin` (the placeholder; the `.sha256` holds the same hash, `80f0f51f...ace5`), compiled into the node for TestNet alone as `CITY_KEYS_TESTNET_SHA256` (`docs/consensus-register.md`). Story 6.7 replaces it with the table `agc_sign city-table-join` makes for TestNet; MainNet's file is replaced by Story 23.9 and no longer moves with it. `verify.sh` checks both and refuses either if its hash is on the list below. |
| `throwaway-city-tables.sha256` | The REFUSE-LIST (Story 6.7a, D-921 (b), layer 4; Story 26.4): the SHA-256 of city keys and whole tables made from a throwaway seed, one `<64 hex>  <label>` line each. `verify.sh` and `genesis/build.sh` refuse MainNet's or TestNet's city key table (LocalNet's is published on purpose and never checked) if the hash of the file, or of any one of its rows, is here, and fail if this file is missing, empty or malformed. It holds the published practice master's four pinned cities on both networks; the whole-table hashes are owed (the `throwaway_city_table_hashes` example of `agc_node` prints them). |
| `verify.sh` | The hash check, `--verify`, the cross-locale determinism check and a tamper check in one pass, by hand or from `.github/workflows/ci.yml`. |

```
sha256sum -c city-zone-roster.csv.sha256
python3 build_roster.py --verify
bash verify.sh          # all of the above, plus the LC_ALL=C / LC_ALL=tr_TR.UTF-8 determinism check, plus the two key files' hashes and shapes
```

⛔ **Never hand-edit `city-zone-roster.csv`.** D-806 and D-808 fixed which cities are on it, D-809 every city's zone and D-843 every city's amount; D-16 fixes every city's zone at genesis.
The wallet shows a country's name from its own display table (`wallet/src/countries.csv`), not from this file.

## What moved out (D-807), and where it is

| was here | now, under `aggora-social-layer/` |
|---|---|
| `roster-2026-11/` (the full lookup `city-roster.csv` with sources, UN names and continents; `countries/`; `alloc_30km.csv`; the coverage table; `build/` with every override and review) | `roster-2026-11/` |
| `cities15000.txt`, `countryInfo.txt` (the pinned GeoNames snapshots, never re-downloaded, D-19) | `geonames/` |
| `city-zone-roster-by-continent.csv`, `country-*.csv`, `geonames-vs-worldbank-population-by-zone.csv`, `wb_urban_population_*.csv`, `top50-countries-agc-per-year.csv`, `cities.py`, `cities_csv/` (the D-9 / D-15 era analysis) | `retired-from-aggoracoin/resources-analysis-2026-09/` |

Older commits still hold the D-9-era files; the git history is a dated record and is not rewritten.

`Diagrams/` and `monetary_systems_dialogue.pdf` are unrelated to the roster and stay.
