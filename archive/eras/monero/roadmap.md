# AggoraCoin — Technical Roadmap

> 🜁 **Aleo base change (2026-09-17):** read [`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) before acting on anything here — it is the canonical register of what the move off Monero preserved and what it broke.
>
> ⚠️ **The gate register travels. Gates tied to the Monero C++ port are `VOID`, not `DONE`** — re-read every status line before acting on one. `G14` is untouched by the move and is now the *only* G7 area the base change did not shrink.

> ⛔ **Ideas this document rejected live in [`rejected-ideas.md`](rejected-ideas.md)** — the reasoning that killed each one, so none is re-proposed without it.

> 📊 **New here?** Start with the [economy diagram](economy-design-diagram.md) — all
> value flows and the treasury gates on one page — then this plan.
>
> A dependency-ordered build plan derived from [`architecture.md`](architecture.md).
> This answers *"what do I build next, and what does it unblock?"* Update the
> status marks as things land. When in doubt, do the lowest-numbered ⬜ item
> whose dependencies are all ✅.
>
> **Last audited against the repository: 2026-08-14.** Every document read in
> full; every reference crate and the C++ port read; the test suites run; the
> Rust↔C++ mirror differentially tested; the working Monero tree inspected. Five
> statuses were downgraded and one claim in another document was falsified.
> **§0 and §1 are the parts to read if you read nothing else.**

---

## 0. State of the repository — what is built, integrated, and true

### 0.1 What runs

| | Evidence |
|---|---|
| **Reference crates: 74 tests pass** | `demurrage-core` 14, `city-dataset` 13, `city-tag` 21, `treasury` 13, `spend-proof` 8, `demurrage-sim` 5 |
| **C++ demurrage: 22 self-checks pass** | `g++ -std=c++17 -O2 test_agc_demurrage.cpp agc_demurrage.cpp` |
| **The fork is really built and really rebranded** | `node/monero/build/release/bin/{monerod,monero-wallet-cli}`, dated 2026-08-11; `cryptonote_config.h` carries `CRYPTONOTE_DISPLAY_DECIMAL_POINT 9`, `COIN 1e9`, `PER_KB_FEE_QUANTIZATION_DECIMALS 5` |
| **`rebrand.py` is genuinely disciplined** | checksum-pinned to Monero v0.18.5.0, refuses to apply unless the upstream file hashes exactly, aborts if any edit does not match exactly once, proven reversible |

F0 is real work, done properly. The 9-decimal redenomination is applied and
compiled.

### 0.2 ⚠️ There are **three** copies of the consensus math, and they have drifted

The architecture assumes two implementations kept in lockstep (§15.5, "the mirror
rule"). There are actually three, because `node/monero/` is a gitignored working
checkout fed by a copy step:

```
reference/demurrage-core/   ──(manual port)──►  node/agc/src/demurrage/   ──overlay.sh──►  node/monero/src/demurrage/
      (the auditable spec)                        (version-controlled)              (gitignored, what would build)
```

~~**Diffing the second and third copies today:**~~

```
- constexpr uint64_t ATOMIC_UNITS_PER_COIN = 1000000000ULL;    // node/agc  — 9 decimals
+ constexpr uint64_t ATOMIC_UNITS_PER_COIN = 1000000000000ULL; // node/monero — 12 decimals, STALE
```

> ### ✅ RE-VERIFIED 2026-08-28 — **THIS DRIFT IS CLOSED. The document was stale, not the code.**
>
> **All three copies now read `1_000_000_000` / `1000000000ULL` — 9 decimals:**
> `reference/demurrage-core/src/params.rs`, `node/agc/src/demurrage/agc_demurrage.h`,
> **and `node/monero/src/demurrage/agc_demurrage.h`.** ⛔ **`overlay.sh` HAS been re-run
> since this was written.**
>
> 📐 **Worth keeping rather than deleting, because the lesson inverted.** This paragraph
> was the project's headline example of *"the plan is more optimistic than the code."*
> ✅ **Checked today, it is the opposite: the code is ahead of the plan.** *A recorded
> defect is a claim with a date on it, and it decays like any other.*
>
> ⛔ **The structural warning below still stands in full** — three copies joined by a
> manual step to a gitignored target is still a bet that someone remembers. **It simply
> happens to have been paid this time.**

~~The redenomination (§10.0, commit `7011764`) names `ATOMIC_UNITS_PER_COIN` in
`agc_demurrage.h` as one of the five constants that must move. It moved in
`node/agc/` and in `params.rs`. **It never reached the working tree**, because
`overlay.sh` is a manual step that has not been re-run since.~~

This is **not currently a consensus risk** — `ATOMIC_UNITS_PER_COIN` is unused by
`decay_factor` and `accrue`, which are pure atomic-unit arithmetic — but three
things follow, and the third is the one that matters:

1. [`city-treasury.md`](city-treasury.md) §4.1's claim that the window constants
   are *"mirrored bit-for-bit into `node/monero/src/demurrage/agc_demurrage.h`"*
   is **false today** for this file. (The `BLOCKS_PER_*` constants do match.)
2. It went unnoticed because **the demurrage module was not wired into CMake and
   was called by nothing** — so the stale copy was never compiled. Story 1.1
   fixed the first half: the module is now compiled and linked (§0.3). It is
   still called by nothing until F1.3/Story 3.2, and — importantly — the new
   configure-time guard checks that the overlaid files *exist*, not that they are
   *current*, so this exact stale-copy drift would still pass it.
3. ⚠️ **The asymmetry is the real finding.** `rebrand.py` — checksum-guarded,
   idempotent, reversible — protects the *display constants*. `overlay.sh` — a
   bare `cp` loop with no guard of any kind — carries the *consensus arithmetic*.
   The well-engineered path guards the cheap thing.

### 0.3 ⚠️ AGC consensus logic is compiled into the node, but still called by nothing

Updated by Story 1.1. What changed, and what did not:

- ✅ `node/monero/src/demurrage/` is now in the build: `node/patches/wire-agc-demurrage.patch`
  adds a guarded `add_subdirectory(demurrage)` to `src/CMakeLists.txt` and links
  `agc_demurrage` into `cryptonote_core`. Configuring without the overlay is a
  `FATAL_ERROR` naming `overlay.sh`.
- ⬜ **Still no Monero source file references `agc_demurrage` or `agc::demurrage`.**
  That is F1.3 / Story 3.2. Until then the archive contributes no objects to the
  final link, so the wiring is verifiable in the build graph, not in `monerod`'s
  symbols.
- ⚠️ The build now catches a *missing or unbuildable* module. It does not catch a
  *stale* one (§0.2), and with no caller it does not catch a changed signature
  outside the module either.

So `monerod` today is still a **correctly rebranded, correctly redenominated,
otherwise vanilla Monero** in behaviour — but the build path that F1.3 needs is
in place, and skipping the overlay now fails loudly instead of silently. F1.1 and
F1.2 remain *standalone, tested mathematics with a CLI bridge validated against
live output heights*; "ported into the fork" is now true of the build, not yet of
consensus.

### 0.4 ⚠️ The design has run ahead of the implementation

| | Count |
|---|---|
| Commits, total | 94 |
| Commits touching `reference/` or `node/` | 21 |
| Commits touching `docs/` | 83 |
| File-touches: `docs` / `reference` / `node` | 231 / 56 / 32 |
| **Last commit touching any code** | `7011764`, **2026-08-11** (the redenomination) |
| Commits since then | 13, **all documentation** |

Nine binding decisions have been taken since the last line of code, and **three
of them are contradicted by code that still compiles and passes its tests**:

| Decision | Recorded | Code today |
|---|---|---|
| ~~`ROSTER_MIN_POPULATION` sizes the roster; **40,000**, gates nothing (G1)~~ ✅ **CLOSED 2026-08-21** — the crate was fixed and this row was never retired. the crate now holds `ROSTER_MIN_POPULATION = 40_000`. ✅ **W2's rename DONE 2026-08-22** — `ROSTER_MIN_POPULATION` in `city-dataset` + `treasury`, and in every document; workspace builds, 13 tests green | 2026-08-12 | ~~`routing.rs:19` — `100_000`~~ — stale; the line moved to `:25` and the value is correct |
| Every roster city hosts a treasury; pooling deleted (G13 pooling half) | 2026-08-12 | `treasury.rs:98` still filters by population; `routing_target`, `Pooled`, `Suppressed` all live and tested |
| Integer counters, `u128` (§15) | 2026-08-12 | `treasury.rs:19` holds a `RistrettoPoint`; **no integer counter exists anywhere** |
| Air / G12 — full spec | 2026-08-12 | no code |
| `X` divides equally ([`Purpose.md`](Purpose.md)) | 2026-08-11 | no code |
| Instamine defence, genesis anchor (§10.5) | 2026-08-12 | genesis tx still Monero's `GENESIS_TX` |
| 6-month city-change floor (§6.1); demurrage ledger (§3.4) | 2026-08-12 | no wallet exists |
| Expulsion (G21); per-city pointers (G20) | 2026-08-12 | social layer, no code |

**This is not a criticism of the sequence** — deciding before building is the
right order, and the documents are unusually rigorous. It is a statement of where
the project actually is: **the specification is roughly a phase ahead of the
implementation, and the reference crates now encode a superseded design in three
specific places.** Anyone reading the crates as "the spec in code" — which is
their stated purpose — currently reads the *previous* spec.

### 0.5 What was measured

| Measurement | Result | Reproduce with |
|---|---|---|
| **Rust ↔ C++ demurrage mirror** (§15.5) | ✅ **identical across 9,929 values**, incl. `u64::MAX` and 8,000 months — *verified for the first time* | `demurrage-core/examples/mirror_dump.rs` |
| **O-1 cost at roster scale** | 🔴 `O(n²)`: 28.3 s / 8.42 MB at n=512 → **~6.8 h, 7.2 GB at n=15,000** | `treasury/examples/o1_cost.rs` |
| **City tag ↔ routing destination** | 🔴 **unlinked** — a Berlin-tagged output credits Tokyo, every proof verifies | `treasury/examples/tag_route_unlinked.rs` |
| **Roster data** | ⚠️ **15 hand-written cities**, not ~15,000 | `city-dataset/data/cities.tsv` |

The three examples were added by this audit as diagnostics. Keep or delete them,
but the numbers should stay reproducible.

---

## 1. Findings that change the plan

Ordered by schedule impact. The first three are new to the documentation set
entirely.

### 1.1 🔴 The city tag does not constrain where demurrage goes

**`TreasuryBook::route` verifies the membership proof, then ignores the tag.** It
routes by `source_city`, a cleartext caller argument, and never checks the two
agree (`treasury.rs:178` gate, `:182` routing). The oblivious path is worse:
`apply_oblivious` (`treasury.rs:141`) takes only `(deposit, c_dem)` — it never
receives the tag at all, so the credited treasury is whatever index the wallet
picked.

Demonstrated: a tag committing to **Berlin**, with a valid membership proof,
credits **Tokyo**. Accepted.

The membership proof establishes *"this tag is **a** roster city."* The property
that matters is *"the demurrage went to the city this output is tagged to,"* and
nothing proves it. [`city-treasury.md`](city-treasury.md) §3.2 calls membership
*"destination validity … the consensus gate against forged-city tags"* — it is a
well-formedness check, not a destination check.

**Why this is not merely theoretical.** The tag is the mechanism behind §0's
bargain — *your fee funds your community*. Unlinked, it also breaks three things
downstream:

| Mechanism | Effect |
|---|---|
| §10.3 / [`Purpose.md`](Purpose.md) subsidy qualification | reads *recent inflow per city*. One wallet sprays demurrage across arbitrarily many cities by rotating the target index — **the dilution attack without needing a wallet per city** |
| §6.1's 6-month city-change floor | two of its three surviving justifications (flooding target-switching, subsidy-eligibility steering) assume the tag controls the destination |
| [`Air-as-a-mechanism.md`](Air-as-a-mechanism.md) §4's `CAP` | sized on per-city income, which becomes steerable |

**The fix pattern is already in this repo.** `spend-proof` proves a *conjunction*
across branches sharing one challenge and one witness index. The same shape ties
the membership branch to the oblivious-update branch. Concrete, buildable, not
new research — but it must be done **before** the proofs are replaced (W1), or
the join gets built twice.

### 1.2 🔴 Three research-grade proofs, no shared witness

1.1 is one instance of a structural gap:

| Proof | Proves | Witness | Status after **2026-08-28** |
|---|---|---|---|
| `spend-proof` | demurrage matches the **real ring member's** amount and age | ring index π | ✅ **LIVE — unchanged, still R9's subject** |
| `city-tag/membership` | the tag commits to **some roster city** | roster index j | ⛔ **OFF THE INFLOW PATH** — `c ∈ roster` is an integer comparison |
| `treasury/oblivious` | **exactly one** treasury is credited | treasury index t | ⛔ **REMOVED** — the destination is declared |

> ### ⚠️ MOSTLY DISSOLVED 2026-08-28 — `architecture.md` §4.3.1
>
> **`j` and `t` are now the same public integer, and consensus compares them
> directly.** The three-way composition problem collapses to **one binding: the
> declared index must equal the *real ring member's* committed tag** — over the
> **ring (16)**, not the roster (15,000), sharing the spend proof's challenge.
> ✅ **CONSTRUCTION SETTLED 2026-08-28** — it folds into CLSAG as a third aggregated statement (a commitment to zero over `G`, the same species CLSAG already aggregates) for **`+32 B per input` and zero extra responses**: `architecture.md` **§4.3.4**. ⛔ **The SECURITY PROOF is not settled** — CLSAG is proved for two aggregated statements, not three. **G7 item, not an afternoon.**
>
> 📐 *The acceptance test below survives verbatim and is now trivially satisfiable:
> a Berlin-tagged output cannot credit Tokyo, because consensus reads both integers.*

~~**No two share a witness.** π, j and t are chosen independently by the prover.~~
The security of the whole inflow path rests on `π ⟹ j ⟹ t`, and that is unproven
at both joins. Each crate defers composition ("still R5 work", "composing with
the treasury/membership routing"); the roadmap read those as remaining polish
rather than as the load-bearing part.

> **This reframes R4 and R9.** Both are correct and tested *as isolated sigma
> protocols*. Neither is finished *as a component of AGC*. The composition is the
> research-grade work, and it is unstarted.

### 1.3 ~~🔴 O-1 cannot run at roster size~~ ⛔ **MOOT 2026-08-28 — O-1 removed from AGC**

> ⛔ **O-1 is gone** (`architecture.md` §4.3.1; the destination is declared). **Every
> measurement below stands and is the record of what obliviousness cost** — it is the
> evidence base `Block-size-constraints.md` and `Monero-framework-limits.md` both rest
> on. ⚠️ **Keep `treasury/examples/o1_cost.rs`.** *Nothing here is a live blocker.*

G13's resolution gives every roster city a treasury, so `n ≈ 15,000` always.

| n | prove | verify | proof |
|---:|---:|---:|---:|
| 16 | 19 ms | 18 ms | 0.01 MB |
| 64 | 340 ms | 375 ms | 0.14 MB |
| 256 | 7.55 s | 6.87 s | 2.11 MB |
| 512 | 28.3 s | 25.8 s | 8.42 MB |

At n=15,000 (×858): **~6.8 h prove, ~6.2 h verify, 7.2 GB proof — per
transaction.** §3.2(3) refreshes every output monthly, so this is the base cost
of *holding* AGC, not a rare event.

Two further defects in the same construction:

- `responses[j][j]` is never read by the verifier and never hashed
  (`oblivious.rs:201–208`) — `n` unconstrained scalars, i.e. 480 KB of padding at
  roster scale **and** a free way to mutate a valid proof into a different valid
  proof.
- Unlike `membership.rs`, which binds `roster.digest()`, **O-1 binds no
  treasury-set identity** — `challenge()` hashes only `updates.len()` and the
  points (`oblivious.rs:81`). The same proof is reinterpretable under a different
  treasury ordering.

> **Half-good news, corrected 2026-08-22 — this block previously read "a few KB
> and milliseconds" and that was true of only one half.**
>
> ✅ **Verification is fixed decisively.** `O(n²)` → one `n`-point multiexp:
> **~6–8 h → ~78 ms** `[MEASURED]`, because 225,000,000 sub-proof checks become
> 15,000. **~380,000×.**
>
> ⛔ **Size is NOT fixed. A log-sized proof is NECESSARY AND NOT SUFFICIENT.** It
> deletes the proof and leaves the **`n` update commitments — 480 KB per
> transaction** — because those are the *state update itself*, not part of the
> proof. That is **3.1× Monero's ~150 KB relay ceiling and 1.6× an entire 300 KB
> block**, so a transaction still cannot be relayed or included. It takes AGC from
> ~3,300,000× Monero to **~231× (~494 KB)**. Still unshippable.
>
> 📐 **The two proofs have opposite profiles and must not be quoted together:**
> `membership.rs` is already `O(N)`, so it gains **~320× on size and under 2× on
> verify**; O-1 is `O(n²)`, so it gains **~380,000× on verify and is floored on
> size.**
>
> ~~⬜ **The only route past the 480 KB is candidate D** (window-batched settlement
> with per-city generators), which has one open item.~~ ⛔ **FALSE AS OF 2026-08-28.**
> **The route taken was option F — publish the destination city** (`architecture.md`
> §4.3.1). **There is no 480 KB: the `n` update commitments do not exist**, because
> there is no `n`-wide update vector. Candidate D is moot and preserved. **Full option landscape and
> the canonical figures: [`Block-size-constraints.md`](Block-size-constraints.md)
> §7 — quote that, do not paraphrase it.**

### 1.4 🔴 The treasury ratchet — the largest unowned question in the project

[`city-treasury.md`](city-treasury.md) §6.5 derives, in closed form:

```
T/(T+H) = d / (s + d)      d = 0.058377/yr (demurrage)
                           s = fraction of its treasury a city spends per year
```

| City spends/yr | Treasuries hold, of **all live AGC** |
|---|---|
| **0% — below quorum: the mandated launch state of every city** | **100%** |
| 5% | 53.9% |
| 10% | 36.9% |
| 25% | 18.9% |

Below quorum, residents lose **half their spendable value in 11.5 years**, 90% in
38.3. No attacker is involved. The document states that the spend rate moves
treasuries' share of supply at year 100 by **~48 points where the emission regime
moves it by ~1**, and that *"calibrating `σ` is the first thing worth doing once
any city is live."*

**It had no roadmap row, no gate and no owner.** Air bounds it for active
cities (53.9% → 45.5% at s=5%) and **deliberately exempts** the 100% case, which
returns to G13. So the single largest long-run variable in AGC's money supply is
tracked only as the membership half of a gate about small cities.

⚠️ And it cannot currently be modelled — see 1.5.

### 1.5 ⚠️ `demurrage-sim` cannot answer any live economic question

R3 was marked ✅ and models exactly one flow: wallets → treasuries. It has **no
emission, no `s`, no `X`, no treasury spending, no Air drain, no quorum**
(`demurrage-sim/src/sim.rs`). Its tests assert value conservation and the §3.1
numbers; both hold.

So the crate that exists to de-risk the economics cannot model **G3**, **§6.5**,
or **Air**. Every open economic parameter — ~~`s`~~ *(removed 2026-08-21)*, ~~`SUBSIDY_CAP`,
`SUBSIDY_MIN_INFLOW`~~ *(both removed 2026-08-22 — Earth is unconditional)*, `EMISSION_SPEED_FACTOR_PER_MINUTE`, Air's `k` and
`DRAIN_NUM` — is a number nobody can currently simulate in this repository. Four
of them are **genesis-frozen** (§4).

### 1.6 ⚠️ The roster pipeline will silently merge cities

`Dataset::new` does `by_id.insert(c.id.0, i)` (`dataset.rs:55`) — **silent
overwrite on duplicate id.** `Roster::new` then sorts and dedups
(`membership.rs:82–83`) — **silent shrink.** Neither warns.

Invisible with 15 hand-written cities. Near-certain with 15,000 compiled from a
real export: the same city name in the same admin division, or two rows that
`normalize()` folds together. The consequence is not cosmetic — **a user picks
city A and their demurrage lands in city B's treasury**, a §0 violation produced
by a data pipeline rather than a mechanism, and very hard to notice.

Related and equally unowned: **`normalize()` is a consensus-relevant
canonicalisation function with no specification beyond its implementation.**
`CityId = FNV-1a(normalize(country)‖normalize(state)‖normalize(city))`, and §6
requires Aggora's geo-finder to compute *identical* ids from the same dataset. It
is a hand-rolled diacritic-fold table that explicitly *"does not attempt full
Unicode NFKD"*. Two implementations in two languages that fold one character
differently produce different `CityId`s for the same city. **Same failure class
as the demurrage mirror gap; §15.5 does not mention it.**

### 1.7 ✅ The demurrage mirror holds — and is now testable

§15.5 requires the Rust reference and the C++ port to agree bit-for-bit. That was
asserted, never tested. Now verified across 9,929 values including `u64::MAX` and
8,000 elapsed months: **they agree exactly.**

The one known divergence is real and correctly documented: Rust's `decay_factor`
carries a `DEMURRAGE_FLOOR` branch (`demurrage.rs:58–62`) that C++ omits by design
(`agc_demurrage.cpp:22–28`). They agree **only** because `DEMURRAGE_FLOOR = None`.
Resolving **G2** to a floor without porting the branch forks the chain.

> **Action:** make the differential dump a CI gate, and extend it to the third
> copy (§0.2). It is the cheapest possible guard on a §14 non-negotiable, and it
> already exists.

### 1.8 ⚠️ Documented but unscheduled

Present in the documents, absent from the previous roadmap:

- **Air advances `cumulative_outflow`** (Air §3: `city.cumulative_outflow +=
  drained`). That counter is simultaneously Air's own gate, §10.3's subsidy
  eligibility input, and the public *"what this city spent"* figure. After the
  first drain the published number **no longer means what a reader will assume**.
  [AIR-1](rejected-ideas.md#air-1) spots the circularity for a rejected
  variant and Air §12 lists the subsidy interaction as open; nothing records
  the semantic change to a user-facing published quantity.
- **Air requires modifying `validate_miner_transaction`** to permit the coinbase
  to exceed `base_reward + fees` (Air §10) — the exact function §15.4 names as
  the one place an error mints coins.
- **`spend-proof`'s soundness rests on a range proof it does not include.** Its
  `B` relation is a congruence mod ℓ; it coincides with the integer equation only
  while `keep` and `V` are `u64`-bounded, which is RingCT's Bulletproof doing the
  work. The crate frames range proofs as needed *"for general (non-exact)
  amounts"*, understating them — they are a soundness prerequisite in the exact
  case too. Raise with **G7**.
- **Stale text in two files.** [`city-treasury.md`](city-treasury.md) §0's summary
  box and `architecture.md` §5.5's gates row still say sub-threshold cities
  publish *"as their pool"*. §2.1 and §4.2 abolished that — publication is gated
  by **`k_in` alone**. §2.1's own *"one detail left open"* then reasons about the
  abolished scheme.
- **G19 may be answerable with "delete it".** §4.2.2 asks openly whether the
  `k_in`/bucket gate earns its place: what it protects is narrow, and *both*
  implementations may cost more than the leak is worth. Settle that before
  designing bucket boundaries.

### 1.9 🔴 The release quorum is a constant; the treasury it guards is not

Raised 2026-08-15 in adversarial review. Recorded in `architecture.md` §7.7 under
*"The residual: tenure is slow, not scarce"*.

§7.7's Sybil-lead-time argument defeats the opportunistic attacker but not the
patient one. **Tenure is bought with calendar, not money**, and calendar is the
one input acquired in bulk at zero marginal cost: register the accounts across
many dormant cities on day one, wait one quarter, and the whole cohort is tenured
and ageing free. "Decide to attack three months in advance" is a schedule, not a
price.

The exposed case is the **dormant-but-tagged** city — diaspora tagged a hometown
and pay demurrage monthly, nobody ever built the Orbit. Tagging is one click;
building a community is not. **This is the expected state of most of the roster**,
which makes it the same class of problem as §7.7's own G13 note rather than an
edge case.

Value enters that treasury through an expensive door and leaves through a cheap
one. Detection cannot close it: **N-8** rules out the identifiers a Sybil detector
needs, and a fully-farmed city has no honest core to propagate trust from — it is
observationally identical to twenty genuine residents of a town nobody else joined.

Two mitigations proposed, both measuring a city against its own pot only so
[`Purpose.md`](Purpose.md)'s no-ranking rule is untouched: **quorum bracketed by
treasury balance**, and **a per-epoch cap on release rate**. Neither is a parameter
yet.

| Owed | Owner |
|---|---|
| Size the quorum brackets and the release cap against a simulated patient attacker | **W3** — and §1.5 says `demurrage-sim` cannot answer a live economic question today, so this is blocked behind making it real |
| Decide whether quorum-scaling penalising success is acceptable | Open design question, no owner |
| Confirm the shared member definition still holds if quorum size varies | **A1 / G16** |

---

## 2. The three tracks

- **Reference track (Rust, `reference/`)** — small, tested, auditable crates that
  pin down each novel idea ("spec-in-code"). ⚠️ Currently encodes a superseded
  design in three places (§0.4).
- **Fork track (C++, `node/`)** — the real chain. ⚠️ Contains **no AGC consensus
  logic yet** (§0.3).
- **Aggora track (social layer)** — ⚠️ **new to this roadmap.** After G5 the
  verifiers *are* the money authority and there is no platform-side backstop. Six
  gates live here. Brief: [`Social_layer_Aggora_Requirements.md`](Social_layer_Aggora_Requirements.md).

Rule of thumb: **design and de-risk on the reference track, ship on the fork
track.** Never invent research-grade crypto for the first time in C++.

### 2.1 Reference track (Rust)

| # | Component | Status | Depends on |
|---|---|---|---|
| R1 | `demurrage-core` | ✅ done, and now **differentially verified** against the C++ port (§1.7). Pending **G2** | — |
| R2 | `city-dataset` | ⚠️ **🟡 (was ✅).** Crate sound; **data is a 15-city sample.** Four things owed: real roster; ~~`ROSTER_MIN_POPULATION` (`routing.rs:19`, still `100_000`)~~ ✅ **value already correct — the crate holds `ROSTER_MIN_POPULATION = 40_000`, verified 2026-08-22 against the crate; this row was stale in both the value and the line number and contradicted §1's own row.** ✅ **Renamed 2026-08-22 → `ROSTER_MIN_POPULATION`, in code and all docs; 13 tests green**; delete the pooling path; **duplicate/collision detection** (§1.6) | — |
| R3 | `demurrage-sim` | ⚠️ **🟡 (was ✅).** Correct for Phase-1 conservation; **models one flow of five** (§1.5) | R1, R2 |
| R4 | `city-tag` | ⚠️ **🟡 (was ✅).** Sound isolated sigma protocol, 21 tests. **Not done as an AGC component** — constrains nothing about the destination (§1.1), and `O(N)`. C-2 doc bug live (`citytag.rs:15` says "GeoNames-derived"; it is FNV-1a) | R2 |
| R5 ⚠️ **rescoped 2026-08-28 (§4.3.1)** | `treasury` | 🟡 **in progress; the two hardest parts unstarted.** ⛔ *O-1 is no longer one of them — it is removed. What remains: the ring-scoped city binding, and migrating the crate to public inflow/outflow counters.* Built: keyless accumulator, membership-gated deposits, O-1, 13 tests. ✅ O-2 dissolved; ✅ attribution resolved. 🔴 tag↔destination unlinked (§1.1); 🔴 O-1 unusable at scale (§1.3). ⬜ Owed: `u128` counters (none exist), publication windows, `k_in`, public balance, delete pooling | R4, **W1, W2** |
| R6 | `payout` | ⬜ not started. Global pool, batch-or-timeout, age-weighted draw, **shape-identical streams (§7.5.1, undesigned)**, replay-protected nullifiers. Params open (**G14**) | R5, R8 |
| R7 | `multisig` | ⬜ not started. **Independent of the entire research-grade spine** — the best available parallel work | (independent) |
| R8 | `credential` — **threshold** blind anonymous credential | ⬜ not started. `[RESEARCH-GRADE]`; needs **G7** and **G18**. Threshold (5-of-8) **from the start** or it is rebuilt | R5, G18 |
| R9 | `spend-proof` | 🟡 **built, previously unlisted.** OR-of-conjunctions, 8 tests; defeats decoy-stuffing and under-routing. Same composition gap as R4 (§1.2); range-proof dependency to state (§1.8) | R1, R4 |
| R10 | `flow` | ⬜ not started, **no code**. Spec complete and buildable. ⚠️ Advances `cumulative_outflow` (§1.8) | R5 counters, R6 |

R4, R5, R6, R8, R9 are the `[RESEARCH-GRADE]` core and **must** be audited before
mainnet.

### 2.2 Fork track (C++, Monero)

| # | Component | Status |
|---|---|---|
| F0 | Fork, rebrand, network IDs / ports / genesis / ticker, private testnet | ✅ **genuinely done.** Binaries built 2026-08-11; 9 decimals, `COIN 1e9`, fee mask restored via `PER_KB_FEE_QUANTIZATION_DECIMALS 5`; `rebrand.py` checksum-guarded and reversible. ⚠️ Genesis coinbase still Monero's `GENESIS_TX` — §4 |
| F1 | Epoch tags + demurrage accrual consensus rule | 🟡 **F1.1 ✅ math** (mirror now *tested*, §1.7); **F1.2 ✅ height bridge** validated against live `get_outs`; **F1.3 ⬜** `[RESEARCH-GRADE]` — core in R9, composition unstarted (§1.2). ✅ **in CMake since Story 1.1**, but ⚠️ **nothing calls it yet (§0.3)**; ⚠️ **overlay drift (§0.2)**; ⚠️ floor mirror gap live until **G2** |
| F1.x | **Wire `agc_demurrage` into the build** — the CMake hook under `node/patches/` | ✅ **done (Story 1.1).** `wire-agc-demurrage.patch` + the module's own `CMakeLists.txt`; applied by `setup.sh`, overlaid by `overlay.sh`; missing overlay is a `FATAL_ERROR` naming it. ⚠️ Guard is existence-only, not checksum — §0.2's stale-copy drift still passes (deferred). No CI/CTest exercises the wiring |
| F2 | Wallet auto-refresh + demurrage ledger (§3.4) | ⬜ ⚠️ §14: **information, never entitlement**; never chain-verified; **no "share your contribution" feature**. Owns **D-2** and **D-6**, and settles whether §4.2.2's count means *active wallets* or *outputs held* |
| FW | Wallet city-picker UI | ⬜ blocked on R2's real roster. Owns the §6.1 6-month floor — **wallet policy, never a guarantee** |
| F3 | Port city-tag + treasury + payout | ⬜ **F3.1** counters + publication (blocked by **G19**); **F3.2** read RPCs (**implement D-1 before the RPC is written**); **F3.3** the consensus port |
| F4 | Checkpointing + founder multisig pointer | ⬜ **before any value-bearing launch.** §10.5's speed-factor choice may lengthen the vulnerable window |
| F5 | **Emission & city funding** — `s`, `X`, qualification, `EMISSION_SPEED_FACTOR_PER_MINUTE` | ⬜ **previously homeless.** `X` mints alongside emission and is deliberately **not** in `already_generated_coins`, so this touches the reward path and §15.4's underflow guard. Blocked by **G3**; genesis-frozen (§4) |
| F6 | **Air** | ⬜ ⚠️ needs an **explicit allowance in `validate_miner_transaction`** (§1.8) |

### 2.3 Aggora track (social layer)

> After G5 the verifiers hold the signing keys. **Nothing but verifier
> eligibility stands between a captured verifier pool and a treasury**, and the
> chain cannot help — it has no notion of identity and must never acquire one.

| # | Component | Status | Gate |
|---|---|---|---|
| A1 | **Verifier eligibility** — random draw from *established* members, never worker-chosen | ⬜ **highest-leverage item here.** Simultaneously the only candidate defence against *n−1* flooding **and**, post-G5, the treasury's defence | **G16** |
| A2 | **Verifier keys** — registration, loss, rotation; non-interactive shares | ⬜ **blocks R8's construction** | **G18** |
| A3 | **Release quorum** — 20 members × 3 months; re-locking; one "member" definition shared with A1 | ⬜ enforced by *withholding credentials* — **needs no consensus change at all** | **G17** |
| A4 | **Expulsion** — procedure only; substance is the city's | ⬜ can freeze a treasury by griefing, or evict residents once quorum is captured, and it **resets tenure** — the only Sybil defence. The vote must be **informed** that N-9 keeps the expelled member's demurrage arriving | **G21** |
| A5 | **Bookkeeping** — committed-but-unpaid; pending-payout state (task + pseudonym only, **never a destination**); tenure; **durable signed mirrorable archive** | ⬜ | — |
| A6 | **Onion by default** for issuance *and* claim | ⬜ deployment decision, not code | **D-3** |
| A7 | **Cities that never reach quorum** | ⬜ 🔴 the launch state of every city; absorbs 100% (§1.4). Every exit blocked: suppression is a free opt-out, other treasuries breaks §0, burning breaks §3, returning breaks §14, Air **exempts** it | **G13** |

### 2.4 Privacy findings with no owner (D-1 … D-6)

Six paths §8.1 does not model, **none mitigated**. Assigning owners is most of
the fix.

| # | Finding | Severity | Owner | Cost |
|---|---|---|---|---|
| D-1 | Counter RPC queries reveal the user's city | **HIGH** | **F3.2** — fetch *all* counters (~240 KB, cacheable). Land it **before** the RPC spec | Low |
| D-3 | Social layer sees pseudonym ↔ IP | **HIGH** | **A6** | Low |
| D-5 | One blinding-reuse bug deanonymizes retroactively | MEDIUM | **R4/R8** — invariant **plus a test**, while both blinding surfaces are being built | Low |
| D-6 | Payout-output consolidation clusters a wallet | MEDIUM | **F2** — segregated payout account | Low |
| D-2 | Mandatory refresh is a timezone and wealth fingerprint | **HIGH** | **F2** — randomised scheduling, broadcast decoupled from online time | Medium |
| D-4 | Universal refresh distorts the decoy age distribution | MED-HIGH | **R9/F1.3 + G7** — raise it *with* F1.3, not after | Hard |

> Two patterns for every new feature: **the map is protected and the query is
> not** (D-1, D-3), and **demurrage forces behaviour, and behaviour is a
> fingerprint** (D-2, D-4).

---

## 3. The review test every new mechanism must pass

Two G12/G13 candidates were killed by one question, and it will kill more:

> ### *What does a user gain by silently changing one dropdown?*

City membership is **self-declared, unverified and freely changeable** (§6, §14),
and the tag is re-blinded into every output. Any rule of the form *"cities with
property P are treated differently"* is an opt-in or opt-out that every rational
holder takes for free. Apply it before designing, not after.

Its companion, from §10.3: **every mechanism keyed on something the chain already
publishes has survived; every mechanism needing the chain to learn something
about *people* has failed.**

---

## 4. ⛔ The genesis freeze list

These share one property: **they must all be settled in the single pass that
regenerates the genesis coinbase**, and none can be retrofitted. `node/params.md`
still records the genesis tx as Monero's `GENESIS_TX`, so that pass has not
happened — the only reason this list is still open.

> ### ⛔ ADDED 2026-08-28 — one review that must happen INSIDE this pass
>
> **Before the freeze pass runs, check this list once against the question:**
> ***"could a city-scoped settlement layer (an L2) be added later without a hard
> fork?"*** The parameters below — the **compiled roster**, **9 decimals**,
> `BLOCKS_PER_EPOCH` = 21,600, `BLOCKS_PER_PUBLICATION_WINDOW` = 3,600,
> `ROSTER_MIN_POPULATION` = 40,000 — are **permanent**.
>
> ✅ **Nothing found so far suggests a conflict** — the grids nest cleanly
> (`21,600 = 6 × 3,600`) and a 3-epoch settlement period nests inside both.
> ⛔ **But "nothing suggests" is not a check, and this one can only be done once.**
> **Costs about an hour.** Context:
> [`L2-layer-considerations.md`](L2-layer-considerations.md) §8.
>
> ⬜ **The L2 is now formally PHASE 6** (`architecture.md` §12), **after the first release
> at the end of Phase 5.** Nothing about it should be designed now.
>
> 🔴 **BUT ITS STATUS CHANGED 2026-08-28: the L2 is REQUIRED, not optional.** The L1 tops
> out at **~1.3–2.5M wallets** — roughly Monero's current size — because **every wallet
> owes one mandatory refresh a month.** ⛔ **Every L1 lever was checked and every one
> fails.** ***Without the L2 there is no version of AGC that serves a global user base.***
> **Therefore this review is CRITICAL, not prudent** —
> [`L2-layer-considerations.md`](L2-layer-considerations.md) §0A.
> ⛔ **This review is the only part that cannot wait — because the parameters it checks
> freeze here, and Phase 6 arrives years after they do.**
>
> ✅ **2026-08-28 — one candidate item came OFF this list.** The **small-city grouping
> rule** looked genesis-frozen, since it seemed to belong to the compiled roster. **It
> does not:** `architecture.md` **§4.3.7** groups cities for **decoy selection only**,
> and decoy selection is **wallet-side standardised policy, not a consensus constant** —
> a node choosing decoys badly harms only its own privacy. ⚠️ **It must still be ONE
> standardised implementation** (D-1: a variant marks its users), **but the threshold can
> be sized after genesis.**
>
> ⛔ **And one item was ADDED and closed the same day: `WATER`**, the reserved index for
> coinbase outputs (§4.3.6). **It IS consensus-critical and must exist at genesis** — a
> chain that cannot say what city a mined coin belongs to cannot validate its first
> spend.

| Item | Gate |
|---|---|
| **External anchor in the genesis block** — a Bitcoin block hash + height postdating the public announcement. Turns *"we promise we did not mine early"* into *"this chain provably did not exist before block N"* | **G9** |
| **Notice period** before genesis | **G9** |
| **Starting difficulty** — ⚠️ delays rather than prevents | **G9** |
| **Disposition of pre-announcement test blocks** | **G9** |
| `EMISSION_SPEED_FACTOR_PER_MINUTE` — ✅ **Decided 2026-08-20: 21** (was 20/21/22 under analysis; a bit-shift, each step exactly doubles the clock). Main curve now reaches tail in year 15, not year 9. Chosen for the governance-currency timing (`architecture.md` §10.5), not the fairness numbers alone — 22 does more for those (61%→73% parity vs 21's 61%→64%). Not yet applied to `cryptonote_config.h:55`; still pending the genesis-regeneration pass | **G3** |
| ⛔ ~~`s` sizing~~ **MOOT — `s` REMOVED 2026-08-21** (`architecture.md` §10.3): miners keep 100% of what they mine. ⬜ **Still open: `SUBSIDY_CAP`, `SUBSIDY_MIN_INFLOW`, recent-period length** — they gate **`X`** as well as they gated `s`, so they survive. ⚠️ Size them against a **full equal share of `X`** (157,680,000 ÷ N per year, flat forever), **not** against an emission-linked figure — the old 46×-error warning was about sizing `s` against tail instead of year-one emission and is now moot. ⚠️ **Their names mislead now that no subsidy exists; a rename is owed.** | **G3** |
| `u128` **wire format** — two `u64` halves through the existing varint/`SWAP64LE` machinery, never a raw `__int128`. A stored format is a hard fork plus a migration | §15.3 |
| **Epoch tag wire format** — fixed-width `uint32`, never a varint. Appears on every output forever, so it cannot be changed without invalidating every coin's age. ⚠️ The *reason* freezes with the value: a varint's length would leak a mint-age bucket through field size alone | **G22** |
| ⛔ **`ROSTER_MIN_POPULATION` = 40,000 AND the roster it compiles** — ⚠️ **added 2026-08-22.** Freezing the *threshold* is necessary and **not sufficient**: `N` is set by threshold **and** dataset together, so two cities added later changes every city's income (`X` ÷ `N`). Since Earth and Water dropped qualification, the roster is the entire recipient set for both, and the canonical list is also what city-tag membership proofs are made against. ⬜ **The real roster does not exist yet — R2 still ships a 15-city sample.** | **G3** *(was G1, closed)* |
| **Epoch-tag activation height** — `0` (the tag rule is active from the first block). Pre-fork outputs are treated as minted *at* this height, so no holder is ever retroactively billed for a period before the rule existed. ⚠️ The *reason* freezes with the value: any non-zero choice would invent a pre-fork period and hand pre-fork holders a maximum demurrage bill — §3.5.4's "confiscation by changelog" — that must be impossible. Any future stored-format hard fork reuses this same non-confiscation rule at the new fork height | **G22** / **G9** |

> **The likeliest breach is not an attacker** — it is the founder testing the
> chain, mining real blocks, and keeping coins never meant to be a stake. One
> laptop alone for one month is **4.04% of all AGC**.

---


### 4.1 ✅ Verified state of every frozen item — **checked against the tree 2026-08-28**

> **The freeze list above says WHAT is frozen. This says whether it is actually IN THE
> CODE.** ⛔ **Checked by reading the files, not by trusting the plan** — and the plan was
> wrong in three places, twice in the code's favour.

| Item | Decided | In the code? |
|---|---|---|
| `CRYPTONOTE_DISPLAY_DECIMAL_POINT` | **9** | ✅ **YES** — `node/monero/src/cryptonote_config.h:80`, applied by `rebrand.py` |
| `COIN` | **1e9** | ✅ **YES** — `cryptonote_config.h:82` |
| `ATOMIC_UNITS_PER_COIN` | **1e9** | ✅ **YES, in all THREE copies** — §0.2's recorded drift is **closed** |
| `BLOCKS_PER_EPOCH` | **21,600** (`6 × window`) | ✅ **YES** — `params.rs:55` and `agc_demurrage.h:53`, **derived rather than duplicated** |
| `ROSTER_MIN_POPULATION` | **40,000** | ✅ **YES** — `reference/city-dataset/src/routing.rs:31` |
| `agc_demurrage` linked into the node | — | ✅ **YES** — `node/monero/src/CMakeLists.txt`, via `node/patches/wire-agc-demurrage.patch` (Story 1.1) |
| ⛔ **`EMISSION_SPEED_FACTOR_PER_MINUTE`** | **21** *(2026-08-20)* | 🔴 **NO — the tree still reads `20`** (`cryptonote_config.h:55`), **and `rebrand.py` has NO RULE FOR IT.** *Not drift — **there is no delivery path at all.*** Decided in six documents, deliverable by none |
| ⛔ **`WATER`** — reserved coinbase index | *added 2026-08-28* | 🔴 **NO** — new today (§4.3.6), unimplemented |
| ⛔ **The compiled roster** | *the dataset, not just the threshold* | 🔴 **NO** — R2 is a **15-city sample**; the real roster does not exist |
| ⛔ **Genesis coinbase tx** | regenerate | 🔴 **NO** — `node/params.md` still records Monero's `GENESIS_TX` |
| ⛔ **External anchor, notice period, starting difficulty, test-block disposition** | ⬜ **undecided** | 🔴 **NO** — **G9, and all four are still open decisions** |
| ⛔ **L2 forward-compatibility review** | *added 2026-08-28* | 🔴 **NOT DONE** — ~1 hour, and it can only be done once |
| ✅ Small-city grouping rule | — | ✅ **OFF this list 2026-08-28** — wallet-side, `architecture.md` §4.3.7 |

#### 🔴 The one finding that is not a to-do

⛔ **`EMISSION_SPEED_FACTOR_PER_MINUTE` is the whole shape of AGC's emission curve** —
main curve ending year 15 rather than year 9, chosen on governance-currency timing
(§10.5). **It is decided, propagated through six documents, and there is no script,
patch or overlay that puts it into a build.** `rebrand.py` handles
`CRYPTONOTE_DISPLAY_DECIMAL_POINT`, `COIN` and `PER_KB_FEE_QUANTIZATION_DECIMALS` **and
stops there.**

> 📐 ***A constant with a decision and no delivery path is not "not done yet" — it is a
> decision the build has never heard of.*** **This is Phase 0's first story.**

---

## 5. Sequenced plan

The spine is short and almost entirely serial. Everything not on it should run in
parallel rather than queue behind it.

```
W2 roster ─┐
           ├─> W1 compose, then shrink ─> R5 done ─> R6 ─> F3 ─> mainnet
R8 ────────┘            ▲                    ▲
                        │                    │
                       G7 ───────── G13 / G19 / G14
```

### Phase 1 now has a machine contract `2026-08-15`

an internal planning record (not published) is the derived contract for
`architecture.md`'s **Phase 1 — Demurrage core**, distilled from `architecture.md`,
[`city-treasury.md`](city-treasury.md) and
[`economy-design-diagram.md`](economy-design-diagram.md). Six capabilities, seven
constraints, five non-goals. Three things it surfaced that this roadmap did not
previously state:

1. **Phase 1 as a shippable unit is `F1 + F1.x + F2`** — the rows exist here but
   were never grouped, so "what is Phase 1" had no answer in the plan. `FW` is
   explicitly **not** in it (blocked on W2's roster), and the §3.4 demurrage ledger
   is deferred out of `F2` for Phase 1 pending the founder's call.
2. **The epoch tag's wire format is undecided, and it is a hard fork.** §4 freezes
   `u128`'s wire format for the same reason but does not list the epoch tag. Every
   output carries it, so it is a stored format that cannot be retrofitted — it
   belongs on the freeze list or on a gate, and is currently on neither.
3. 🔴 **Phase 1's central capability has an unmitigated HIGH finding against it.**
   Wallet auto-refresh *is* the mechanism §2.4's **D-2** (mandatory refresh is a
   timezone and wealth fingerprint, HIGH) and **D-4** (universal refresh distorts
   the decoy age distribution, MED-HIGH) describe. Both are owned by `F2`, neither
   is mitigated. **Phase 1 cannot ship its own headline feature without answering
   D-2**, and nothing in this plan previously said so.

⚠️ The spec is derived from `.memlog.md` by `bmad-spec` and is its single writer.
Do not hand-edit `SPEC.md`; re-run the skill so the log stays the decision-of-record.

### ⚠️ Story 2.3 shipped without an independent adversarial review `2026-08-16`

Epic 2 (F1.1, the epoch tag) was built through a hybrid loop — DeepSeek for
implementation, Opus for review — precisely so nothing shipped on one model's
unverified word. Every story except one got that. **Story 2.3** (`reject an
output whose tag does not match reality`, the consensus rule closing the
free-money hole an unvalidated epoch tag would otherwise leave open) did not.

Its dev session hit a compaction failure mid-run (151 forced compactions from
an undersold context-window setting) and was manually closed out by the
coordinating session — patch identity confirmed byte-exact, the function it
calls confirmed real and already tested elsewhere, the target confirmed to
compile. That is real verification, but it is not adversarial: nobody was
trying to break it. A re-queue for a genuine Opus pass was attempted twice and
failed both times at the dev→review handoff, most likely the account-wide
usage limit shared between the coordinating session and every spawned review
session. The second attempt did produce a second opinion — DeepSeek's own
internal self-review, three subagent passes, twenty candidate findings, all
triaged to zero real issues — which is corroborating, not independent.

**Accepted as-is rather than retried a third time.** The implementation is
verified correct by two people who were not looking for reasons to reject it.
Full record: `archive/planning/stories.md`'s 2-3
comment, and `spec-2-3-reject-an-output-whose-tag-does-not-match-reality-2.md`'s
`## Verification` section. If this consensus rule is ever audited or extended,
close this gap first — it is the one path in Epic 2 that was never actually
attacked.

### W0 — reconcile code with the decisions already taken `⚡ first, and small`

§0.4: three binding decisions are contradicted by code that still passes its
tests, and the crates are supposed to *be* the spec. Until this lands, every
downstream measurement is taken against the previous design.

Fold into W2 where they overlap, but treat as its own gate: **the reference
crates must not encode a superseded spec.** Also re-run `overlay.sh` and fix the
`ATOMIC_UNITS_PER_COIN` drift (§0.2).

### W1 — compose the proofs, then make them log-sized ~~`🔴 CRITICAL PATH`~~ ⚠️ **RESCOPED 2026-08-28 — no longer critical path**

> ### ⚠️ W1 IS NOT WHAT IT WAS. Read this before working any step below.
>
> **The founder adopted BSC-4 on 2026-08-28** (`architecture.md` §4.3.1): the destination city
> is declared in the clear. **Steps 2 and 3 are moot for the treasury credit** — there
> is no `n`-parameterised proof left on the inflow path, so nothing to shrink and no
> cadence to restructure.
>
> | Step | Status |
> |---|---|
> | **1 — bind the witnesses** | ✅ **CONSTRUCTION SETTLED 2026-08-28.** Four aggregated CLSAG statements — key, amount, **city** (§4.3.4) and **demurrage** (§4.3.5) — all commitments-to-zero over `G`, `+32 B` each per input. ⛔ **The remaining open item is the AGGREGATION PROOF: CLSAG is proved for two statements, not four. One G7 item covering both** |
> | **2 — log-sized one-of-many** | ⛔ **MOOT for the treasury credit.** ⚠️ *Still wanted for the spend proof / R9 — do not discard the Curve Trees research* |
> | **3 — restructure settlement cadence** | ⛔ **MOOT.** Candidate D is preserved as a construction, not a plan; **D.4a blocks nothing** |
>
> ⛔ **The acceptance criterion below is now MET by construction, not by cryptography** —
> a proof under 10 KB and verification under one second are both trivially satisfied at
> ~2.46 KB per transaction (`Block-size-constraints.md` §7F.1). *Do not close W1 on
> that basis alone: **step 1 is still
> unbuilt and unverified.***

Two jobs, and **the order matters**: composing first means the composition is
designed once; shrinking first means building the join twice.

1. **Bind the three witnesses** (§1.1, §1.2): the membership branch, the
   oblivious-update branch and (for F1.3) the spend-proof ring branch must share
   a witness index. `spend-proof`'s OR-of-conjunctions is the pattern.
2. **Replace `O(n²)` / `O(N)` with a log-sized one-of-many proof**
   (Groth–Kohlweiss / Bulletproofs), binding the treasury-set digest the way
   `membership.rs` already binds the roster digest, and dropping the
   unconstrained `responses[j][j]` slots (§1.3).
   ⛔ **NECESSARY, NOT SUFFICIENT (2026-08-22).** This step fixes verification
   (~8 h → ~78 ms) and leaves **480 KB of `n` update commitments per
   transaction**, which no proof system removes. See §1.3.
3. ⬜ **Restructure the settlement cadence** — the `n`-wide credit must move from
   per-transaction to per-window, or step 2 lands at ~231× Monero (~494 KB) and still
   cannot be relayed. **Candidate D,
   [`Block-size-constraints.md`](Block-size-constraints.md) §7D, has one open item
   (D.4a) and is the only route recorded.** ⛔ **MOOT 2026-08-28 — see the banner at the
   head of W1. Option F removed the `n`-wide credit entirely; there is no cadence left
   to restructure.**

**Acceptance:** a Berlin-tagged output **cannot** credit Tokyo — assert it as a
test, with `treasury/examples/tag_route_unlinked.rs` as the negative case; prove
and verify at n=16,384 in **under one second** each with a proof **under 10 KB**;
existing soundness tests still pass.

> ⛔ **The 10 KB half of this acceptance is UNACHIEVABLE by step 2 alone, and was
> written before O-1 was costed (2026-08-22).** The `n` update commitments are
> 480 KB whatever the proof costs. **Meeting it requires step 3.** The
> under-one-second half is comfortably met — ~78 ms measured. **Do not close W1
> against the size criterion by shrinking the roster; see
> [`Block-size-constraints.md`](Block-size-constraints.md) §7E.**

> ### ✅ 2026-08-28 — **G7 is now ONE gate at ONE function, not a scattered dependency**
>
> ⛔ **`AGC_RING_BINDING`, one flag, in-tree, at `verRctCLSAGSimple`** —
> `architecture.md` **§11.1.** Behind it: the **four-statement CLSAG aggregation** and
> nothing else. Above it and **ungated**: the demurrage arithmetic, the epoch grid,
> treasury state and counters, city routing, the two-output rule, decoy grouping, the
> refresh scheduler, the roster, **and the `slack` range proof.**
>
> 📐 ***The list of things G7 does not touch is most of the project*** — which is the
> answer to *"what does shipping actually require?"*, and it now fits on one line.
>
> ⛔ **The `CLEARTEXT` path is IMPOSSIBLE on mainnet — asserted, and covered by a test
> that fails if the assertion is removed.** *A `TODO` is a note to a person; a seam is a
> thing the compiler enforces.*

**Needs G7** for review — but do not wait on a cryptographer to *start*. The
constructions are published, and the reference crate is the right place to get it
wrong first.

> ⚠️ **One question for G7 rather than a decision to take alone:** whether the
> update set must genuinely be all `n`, or whether a fixed anonymity subset would
> do. A *wallet-chosen* subset leaks by intersection across repeated deposits —
> the shape this design keeps re-encountering — so it is not a free optimisation.

### W2 — make R2 real `⚡ cheap, unblocks four things`

Compile the roster at **population ≥ 40,000** (~15,000 cities); rename
`ROSTER_MIN_POPULATION` → **`ROSTER_MIN_POPULATION`** (the current name is exactly how it
came to be misused); **delete** `routing_target`, `RoutingTarget::{Pooled,
Suppressed}`, `RouteOutcome`'s `pooled_from`/`Suppressed`, `TreasuryBook::new`'s
population filter and their tests; fix C-2's doc comment and build R4's tests via
`CityId::from_parts`.

⚠️ **And add what §1.6 shows is missing:** assert **zero id collisions and zero
duplicate normalized triples** at dataset load, loudly. Today both are silent
(`dataset.rs:55` overwrites, `membership.rs:83` dedups), and a collapsed duplicate
routes a user's demurrage to a different city.

⚠️ **Also owed here:** a written specification of `normalize()` plus a shared test
vector file, because Aggora must reproduce `CityId` exactly (§1.6).

**Acceptance:** `n` is a real number; every roster city has a treasury; W1's
benchmark runs at true roster size; loading a dataset with a deliberate duplicate
**fails**.

### W3 — model the economy `⚡ modelling, not crypto — fully parallel`

Extend `demurrage-sim` to the flows it lacks (§1.5): emission, `s`, `X`
equal-split qualification, treasury spending at rate `σ`, the Air drain, the
quorum gate. This is the only way to answer:

- **G3** — ~~`s`, `SUBSIDY_CAP`, `SUBSIDY_MIN_INFLOW`~~ *(all three removed; `s` 2026-08-21, the other two 2026-08-22)* and
  `EMISSION_SPEED_FACTOR_PER_MINUTE`, all **genesis-frozen** (§4);
- **§1.4's ratchet** — reproduce `T/(T+H) = d/(σ+d)` in the crate, including the
  discrete-vs-continuous divergence §6.5 records, and the `s = 0` case;
- **Air's `k` and `DRAIN_NUM`** *(⛔ the `SUBSIDY_MIN_INFLOW` interaction is moot — constant removed 2026-08-22)* its §12
  leaves open;
- **§1.9's quorum brackets and release-rate cap** — size both against a *patient*
  attacker who captures a dormant-but-tagged city, and note that ~~`SUBSIDY_MIN_INFLOW`~~ *(removed 2026-08-22)*
  must be sized against demurrage the attacker **recovers** from the treasury they
  are farming, not demurrage they spend.

⚠️ Per §5.8's retained lesson: measure every subsidy as an **annual rate**, never
a lifetime total.

### W4 — close the cheap, dangerous gaps `⚡ hours`

1. **Decide G2 (demurrage floor).** Last blocker on R1, and the C++/Rust floor
   divergence is live until it resolves. If the answer is "no floor", say so in
   both files and delete the Rust branch — do not leave them agreeing by
   coincidence.
2. **Make the mirror dump a CI gate** (§1.7), extended to the third copy (§0.2),
   and **give `overlay.sh` a guard** in the spirit of `rebrand.py` — the
   consensus arithmetic deserves at least the discipline the display constants
   already get.
3. **Write D-1 into the F3.2 RPC spec now**, before the RPC exists.
4. **Fix the stale group-publication text** in [`city-treasury.md`](city-treasury.md) §0
   and `architecture.md` §5.5; correct §4.1's "mirrored bit-for-bit" claim (§0.2).

### W5 — start the long-lead gates `📅 today`

**G6 (legal)** and **G7 (cryptographer)** have lead times in months and gate
mainnet regardless of code quality. G7 now has a concrete opening question —
W1's composition and the log-sized replacement — which is far easier to engage on
than *"please review our design."* Bring §1.8's `spend-proof` range-proof
dependency and **D-4** to the same conversation.

### W6 — stand up the Aggora track `⚠️ the largest unmanaged risk`

Priority order: **A1 (G16)** — post-G5 it is the treasury's only defence and the
only candidate answer to flooding; **A2 (G18)** — R8 cannot start without it;
**A3 (G17)**; **A7 (G13 membership half)** — not an edge case, the launch state of
every city.

### Parallel, unblocked

**R7 → F4** (multisig, rotation, checkpointing) is independent of the entire
research-grade spine and must ship before any value-bearing launch. **F1.x** (the
CMake hook) is small and turns silent drift into a compile error. **F2** owns
three of six D-findings.

### ❗ What NOT to do first

- **Do not start R6.** Unblocked on paper (O-2 dissolved), blocked in practice by
  W1 and R8.
- **Do not shrink the proofs before composing them** (§1.1) — that builds the
  join twice.
- **Do not port anything research-grade into C++** (F3.3). The reference track
  exists so the expensive mistakes stay cheap.
- **Do not regenerate genesis** until every item in §4 is decided. One shot.

---

## 6. Decision gates

### Resolved

| Gate | Resolution |
|---|---|
| 🔴 **G1 — REOPENED 2026-08-28** ⛔ **`ROSTER_MIN_POPULATION` now CONTROLS THE MONEY SUPPLY.** With `X` per-city (`Earth-as-a-mechanism.md` §0A), `X_total = 10,512 × N`, so the threshold that sizes `N` sizes emission. **G1 was closed on the premise that it *"gates nothing"* — that premise is gone.** *Original finding below, kept:* | ✅ `ROSTER_MIN_POPULATION` *(renamed from `MIN_POPULATION` 2026-08-22)* **sizes the roster**; it gates nothing *directly*. Floor = **40,000 people** ⛔ **FIXED — a hard number, the founder 2026-08-22**; roster = **~15,000 cities** — two distinct numbers. ✅ **True in code**: `routing.rs:25` = `40_000` *(verified 2026-08-22)*. ⚠️ **AMENDED 2026-08-22 — the finding needs a qualifier.** It still gates nothing, but since Earth and Water both dropped their qualification tests, **roster membership IS the recipient test for every protocol flow to cities.** It is not a gate; it is now the *sole determinant*. **Therefore also tracked under G3 and on the §4 genesis freeze list.** ✅ **Renamed 2026-08-22 (W2 closed):** `ROSTER_MIN_POPULATION` everywhere — code and docs. |
| ~~G5~~ | ✅ **Verifier-threshold, 5-of-8.** The platform holds no money authority. ⚠️ Makes **G16 load-bearing for fund security** and forces R8 to be a **threshold** construction |
| ~~G12~~ | ✅ Gated ~2%/yr drain above `5 ×` trailing-12-epoch income, to miners. ⚠️ The **gate is load-bearing** — ungated, it converts *frozen* into *confiscated*. ⛔ Does **not** solve capture (G16) and **exempts** the below-quorum case, which returns to G13 |
| ~~G13 (pooling half)~~ | ✅ Misdiagnosed: small cities were pooled because they had **no treasury**, and that filter existed to bound O-1's cost, not for privacy. ⚠️ **Not yet true in code** — W2. Cost transferred to G7, and §1.3 now prices it |

### Blocking, in dependency order

| Gate | Decision needed | Blocks |
|---|---|---|
| **G7** | **Engage a cryptographer.** *(⚠️ **Cost model superseded 2026-08-28**: the shipping transaction is **~2,516 B = 1.15× Monero** with the spend proof, and the UTXO cap was re-derived — `Monero-framework-limits.md` T-2. Historical: [`Block-size-constraints.md`](Block-size-constraints.md) — prototype tx is 1,318× Monero; a viable one ~5×; **verification, not bytes, caps the UTXO set at 3.5–20% of Monero's**.)* Opening question: **W1** — proof composition, then the log-sized replacement. Then R9's OR-of-conjunctions and its range-proof dependency, R8's threshold blind signature, the subset-draw entropy source, and **D-4** | 🔴 **W1 → R5 → R6 → F3 → mainnet** |
| **G2** | Demurrage floor — 50% of face, or none? ⚠️ **Live C++/Rust divergence until answered** | R1, F1 |
| **G22** | ✅ Settled 2026-08-15: **epoch tag is a fixed-width 32-bit unsigned integer**, never a varint. ⚠️ **The rationale is the decision** — a varint's *length* varies with its *value*, so the byte size of the field would leak a coarse mint-age bucket without anyone decoding it, and transaction size would then carry two signals instead of one. Fixed width is the house rule on this chain for the same reason Monero pads: **a field's size must never carry meaning**. Also avoids data-dependent branching in consensus parsing, which cannot be hardened later on a genesis-frozen format. 32 bits covers ~350,000 years at 21,600 blocks/epoch. **Genesis-frozen (§4)** | **F1.1**, Epic 2 |
| **G18** | Verifier key registration, loss, rotation *(threshold resolved: 5-of-8, non-interactive shares)* | **R8**, hence R6 |
| **G16** | Verifier eligibility — random draw from *established* members. Post-G5 this defends the treasury, not just the batch | **A1**, the only flooding defence |
| **G13** *(membership half)* | Cities that never reach quorum absorb 100%, permanently. **Circular:** any mechanism letting a locked city decide needs an authority, and quorum is the only chain-visible one | **finalizing R5**, A7 |
| **G3** | ✅ Settled: **`X` alone funds cities — ⛔ `s` REMOVED 2026-08-21** (miners keep 100% of what they mine; `architecture.md` §10.3). `X` divides **equally** (never ranked); 9 decimals; **48.23B at yr 100** *(⚠️ 2026-08-22: incl. Fire; 47.23B before)*; **`EMISSION_SPEED_FACTOR_PER_MINUTE` = 21** (main curve ends year 15). ⛔ ~~Open: `SUBSIDY_CAP`, `SUBSIDY_MIN_INFLOW`, recent-period~~ **ALL THREE REMOVED 2026-08-22 — Earth is unconditional ([`Earth-as-a-mechanism.md`](Earth-as-a-mechanism.md) §2); nothing to size or rename.** ⛔ **NEW under G3 in their place: `ROSTER_MIN_POPULATION` = 40,000 and the compiled roster.** With qualification gone, the roster *is* the recipient set, so the floor and the dataset together set every city's income (`X` ÷ `N` = **10,512/yr** at `N` = 15,000). **Value fixed by the founder 2026-08-22; the compiled roster is not yet built (R2) and must be frozen in the genesis pass.** ✅ **The old warning here is resolved:** it read *"`s` is the only flow reducing miner reward — if 'miners keep 100%' is an invariant, `s` goes."* It was an invariant, and `s` went. **Needs W3** | **F5**, genesis |
| **G19** | Depositor-count buckets — boundaries (lowest doubles as `k_in`) and hysteresis. ⚠️ **First decide whether the gate earns its place at all** (§1.8) | **F3.1** |
| **G14** | Decided: `PAYOUT_BATCH_MIN` **7**, `PAYOUT_BATCH_TIMEOUT` **1800 blocks**, flat bounded-ratio weighting. Open: `PAYOUT_POOL_MIN` (must exceed 7 *and* be low enough that releases are frequent — it is what actually controls membership ambiguity), `α`, grinding-resistant entropy. ⚠️ **Flooding has no defence specified** | **R6 scope** |
| **G9** | Fair launch — all three commitments hold. ⛔ **TWO departures must be disclosed** *(2026-08-21: `s` was removed, so the list shrank — **"miners keep 100% of what they mine" is now true with no exception**, and there is no early redirect to explain):* `X` (AGC is neither "100% mined" nor on Monero's supply total); and the **structural advantage of founding a city early** (year-10 ≈ 57% of year-1). ✅ **The fourth gap is now a decided property, not an undecided gap:** AGC has **no development-funding mechanism at the protocol level, by decision** (2026-08-21). The one candidate ever proposed — a "Foundation" for organizer-risk compensation — is removed from AGC entirely; it died three times. **Full record: [`rejected-ideas.md`](rejected-ideas.md#fnd-1) → FND-1…FND-4; long-form [`Foundation-as-a-mechanism.md`](Foundation-as-a-mechanism.md); terse `architecture.md` §10.7.** This puts AGC in exactly Monero's position — the CCS is off-protocol, funded proposal by proposal from voluntary donation, and **G9 should disclose it that way.** ⚠️ **The human problem is not solved, only un-owned by the protocol:** people organizing in hostile jurisdictions still take real risk and will not be compensated by AGC. State that plainly rather than let the removal read as a fix. | **genesis** (§4) |
| **G4** | Multisig M-of-N, jurisdictional spread, successors (default **4-of-7**) | R7, F4 |
| **G10** | Checkpoint cadence and retirement hashrate. ⚠️ Interacts with G3 — a slower curve lengthens the young-chain window | F4 |
| **G17** | Re-locking (already-approved payouts must still settle), shared "member" definition | A3, R6 |
| **G21** | Expulsion — procedure only. Must not drop a city below quorum alone, must not rest with the payout-verifier set, and the vote must be **informed** | A4, entangled with G17 |
| **G15** | Pre-registration economics — fee and/or per-wallet-per-epoch cap | R8 |
| **G8** | Urgent-payout path — is the 7-day cap enough? | R6 design |
| **G11** | §8 threat-model review, **including D-1…D-6** | mainnet |
| **G6** | Legal review | *any* public launch |
| **G20** | Per-city platform pointers — **not for launch**. First obstacle is a wall: residence is unverifiable by design | post-launch |

G6, G7 and G11 are not code and not optional. G3 and G9 gate *mainnet* economics,
not the already-done rebrand-only F0.

---

## 7. The reminder that outranks the rest

> From §12: the single highest-leverage thing for AGC's *success* is growing the
> Aggora community (demand), not the cryptography.

That reads as a caveat and is better read as a scheduling instruction. The
research-grade spine is long, serial, and gated on a cryptographer who has not
been engaged. §2.3's Aggora track is short, parallel, needs no novel
cryptography — and is where both the demand and the largest current security risk
live. **Prove the social layer while the chain work is blocked on G7, not after.**
