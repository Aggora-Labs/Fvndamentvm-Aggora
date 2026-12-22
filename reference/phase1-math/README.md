# `phase1-math` — the specification's executable twin

**`docs/design.md` is the authority. This crate exists to prove the claims it makes**, so
that a number in the spec is a tested number rather than an asserted one.

```
cargo test --release -- --nocapture
```

**90 tests. Each corresponds to a claim in the spec — a failure means the spec is wrong, not
the test.** `tests/spec_claims.rs` names the section each one comes from; `tests/roster.rs`
(Story 1.17) validates the committed genesis roster (below).

Story 1.21 added the D-45/D-46 city-side rules to `Treasury` and `Award`: the Work-In-Progress pair `encumbered_total`/`disencumbered_total` (§5.2), `open_epoch`/`encumber`/`claim` under the monthly commitment cap (§5.2a: `max(available×10/100, ANNUAL_DEPOSIT/12)`, snapshotted and stored at the epoch boundary, claims only, releases uncapped), and `release_tranche`/`expire`/`cancel` (§6.5a). `release_tranche` is the only method that moves money out of a treasury (D-51: the uncapped `try_release` was removed). The counter fields are still public, so this holds for the crate's methods, not against a caller that writes a field directly: the node calls the methods and never writes the fields (NFR4); `try_available` returns `Err` rather than panicking when the counters exceed `inflow` at the epoch asked (epoch order itself is enforced by `open_epoch`). Signatures are not modelled.

Story 5.1a added `CityKeyTable` (`tests/city_keys.rs`, 9 tests): `city_key[city]`, one public key per city, **28,414 entries and 28,414 distinct keys** (D-45 item 4, refused at construction; 28,536 under D-806, 34,100 before it), and the one rule `verify_city_sig<S: SignatureScheme>(city, msg, sig)`: a signature is checked against *that* city's entry, an off-roster city is refused, and a re-point changes exactly one entry. The scheme is abstract here and real Ed25519 in the tests (a dev-dependency); the node supplies `Ed25519Strict` and calls this rule rather than re-implementing it (NFR4). No private key is committed: the tests draw theirs from the OS.

Story 23.1 (D-844) added the hybrid authority signature rule, `verify_hybrid` (`docs/mechanisms.md` §1.5: Ed25519 AND SLH-DSA-SHA2-128s, both required, Ed25519 first), which takes the two half-verifiers from its caller; `SignatureScheme` gained a key type that defaults to the 32-byte city key. Ruled, not yet used by the node. `tests/hybrid_signature.rs` supplies the real halves (dev-dependencies only: `slh-dsa`, `fips205`, `serde_json`, `sha3`, beside `ed25519-dalek` and `sha2`), checks them against the NIST ACVP vectors in `tests/vectors/slh-dsa-sha2-128s/` and against `fips205` on 1,000 messages (about four minutes on the main machine), and pins the known answers of `mechanisms.md` §11 T35-T36 with published, worthless seeds. `[CANDIDATE]`; nothing clears I-9.

⛔ **This is a model, not the implementation.** The implementation will be AGC node code and a Noir circuit (`docs/design.md` §3).
What is proven here is the **arithmetic**: that the `k_table` is exactly the stepwise rule,
that `owed` is the minimum integer satisfying the consensus inequality, that value is never
created or destroyed, that the counters only rise and `R-14` holds, that four tranches
pay exactly the award with no dust, and that the Mechanism 1 zone deposit is exact at every
whole year and never accumulates error within one.

## Mechanism 1: the zone deposit (D-9, D-13, D-14, D-809)

`ANNUAL_DEPOSIT: [u128; 5]` (and `zone_amount(zone)`) transcribes the ladder's five amounts, defined in `docs/mechanisms.md` §2
— Z1 60,000 · Z2 40,000 · Z3 20,000 · Z4 8,000 · Z5 4,000 AGC/city/yr — expressed in AGC's base unit (`COIN = 1e9`, 9 decimals).
⛔ **Since Story 1.24 (D-809 item 7) a city's rate is NOT its zone's amount:** D-843's country allotment (population, land and GDP, with Rule B's ceiling, `docs/mechanisms.md` §2) scales every city of a
country by one factor and floors to whole AGC, so each city's amount is frozen in the roster (`agc_per_year`), and every
accrual takes the city's OWN rate. `deposit_in(annual_rate, epoch_now, admission_epoch)` implements D-14's accrual, **rounding once**:

```
floor((epoch_now − admission_epoch) × annual_rate / 12)
```

where `annual_rate` is the roster's `agc_per_year × COIN` (`entitlement`, `Treasury::new` and `validate_decision`'s roster take
the same per-city rate). Most annual figures do not divide evenly by 12; working the entitlement out from the yearly figure and
rounding a single time (rather than accumulating a pre-rounded monthly rate) keeps the result exact at every whole year and
short by less than one base unit within a year, with no drift over time. An accrual that would pass 2^128 is a hard `Err`, never
a wrapped value. This replaces the pre-D-9 flat `DEPOSIT_PER_CITY_PER_EPOCH` constant, which contradicted `docs/economy.md`
(FINAL, D-13).

⚠️ **A green suite says nothing about circuit soundness.** Invariant `I-9` — no
under-constrained proof — is untouched by any of this, and external cryptographic review is
still required before mainnet.

## The frozen genesis roster (D-806, D-808, D-809, D-16; Stories 1.17, 1.24)

`Resources/city-zone-roster.csv` is AGC's genesis city roster: **28,414 cities** (D-808, 2026-11-13: D-806's 28,536 after a
country-by-country resolution of duplicates; D-806 replaced D-9's 34,100-city GeoNames roster). Since D-809 `population` is the
city's REGION population, `zone` the ladder on it, and `agc_per_year` the city's own amount after D-843's country allotment (Story 1.26; the flat 9 % cap of D-809 is history). Since D-807 it is the lean chain file:
`city_index,city_uid,name,country_iso2,latitude,longitude,population,zone,agc_per_year`, `city_index` being the row
position and the city's id, `city_uid` (a town's geonameid, or 10¹⁰ + a UN city's code) ascending, and the coordinates
making every row identifiable without any numbering. It is projected by `Resources/build_roster.py` from the social
layer's `roster-2026-11/city-roster.csv`, the accepted UN-first list, which lives outside this repository with its
provenance, overrides and inputs (D-807).

```
sha256  2e68c4d92a180771ba1e966f20e78688bf5b3e135184b0c2d5143fd34bf1b698
```

From the repo root:

```
(cd Resources && sha256sum -c city-zone-roster.csv.sha256)
python3 Resources/build_roster.py --verify     # check only, no writes; re-projects from the social layer's source only where it is present
bash Resources/verify.sh                       # both of the above, plus the locale and tamper checks
```

⛔ `python3 Resources/build_roster.py` **without** `--verify` overwrites `city-zone-roster.csv`
and its `.sha256`. It exists to show how the file was produced, not to be run against the frozen
roster.

`tests/roster.rs` reads the committed CSV with `include_str!` (the same pattern
`the_frozen_file_is_the_rule_at_every_entry` uses for `k_table.bin`) and checks: exactly
28,414 rows; an INDEPENDENT recomputation of D-843 from the file and `Resources/allocation-inputs-worldbank.csv` (the ladder on each row's
region population, the score and multiplier, the protected 2,000,000 AGC, Rule B's ceiling, the floor; in f64, the exact
`Fraction` gate being `build_roster.py --verify`) equals every row's `zone` and `agc_per_year`; China, India and the United States are
held at their ceilings and no country is above its own; a Chinese Z3 city receives 6,922 and an Indian one 5,276; the inputs file matches its sha256; `city_uid`
strictly ascending and following its rule; every row unique by `(name, country, latitude, longitude)`; the five zone counts
(167 · 899 · 5,349 · 9,219 · 12,780) and the 236,732,605 AGC/yr total, equal to `CITY_ACCRUAL_CEILING` (D-843); that a
population exactly on a floor is in the higher zone (D-16); and that `city-zone-roster.csv.sha256` names this roster. The
file's bytes are verified with `sha256sum -c`, the same way `k_table.bin`'s are.

The Foundation's permutation (`city_permutation.bin`, 28,414 little-endian `u16`s, sha256 `c32ff67a…`, Story 1.26; `3f164ecc…` under D-809, `ec9a57ad…` under D-807, `eec4aa00…` under D-806) is derived from this
file's bytes by `cargo run --release --bin gen_city_permutation`, and `tests/permutation.rs` re-derives it.

## The frozen `k` table (D-6, decided 2026-09-18)

`k_table.bin` is AGC's genesis demurrage table: **7,910 entries** (`n = 0..=7,909`, the age at
which `k` first reaches zero). Entry `n` sits at byte offset `16·n` as a `u128`, little-endian,
with no header: **126,560 bytes**. It is `u128` because entry 0 is exactly `2^64`.

```
sha256  dd653c0e9a1dfe213070ed16276689193de7ef042650f9520188f61779249561
```

```
cargo run --release --bin gen_k_table   # regenerate: must reproduce the committed file byte for byte
sha256sum -c k_table.bin.sha256         # verify: k_table.bin: OK
```

`the_frozen_file_is_the_rule_at_every_entry` checks the committed file against `k_stepwise`, the
multiply-and-floor definition, at every entry. ⛔ **Never regenerate it any other way.**
Exponentiation or floats give different numbers, and a different table is a fork.

## The `owed` vectors for the payment circuit (Story 2.4)

`src/bin/gen_owed_vectors.rs` writes the vectors the payment circuit is checked against, as CSV `amount,age,k,owed`:

```
cargo run --release --bin gen_owed_vectors > owed_vectors.csv    # 10,540 rows, deterministic
```

Every number is this crate's: `k` is the frozen table's entry for `age` and `owed` is `owed()`, the one copy of the rule (NFR4), and each row is
re-checked against the consensus inequality with checked integers before it is written. The set is every age `0..=7,909` once, a boundary block
(amounts around 0, 1, one coin, 2^63 and 2^64 − 1 against the ages that matter, and past the table's end), and 2,500 random pairs.
`circuits/payment/harness/tests/vectors.rs` feeds them to the circuit and requires it to agree. **It is a binary, not a test: the suite is still 90 tests.**

## The emission schedule for the private network (Story 4.1)

`src/bin/emission_schedule.rs` prints `block_reward` for blocks `1..=N`, one per line, in atomic units:

```
cargo run --release --bin emission_schedule -- 100
```

`testnet/scripts/agcnet.py`'s coinbase audit checks what the running nodes minted against it, so the harness keeps no copy of the rule (NFR4).
**It is a binary, not a test: the suite is still 90 tests.**
