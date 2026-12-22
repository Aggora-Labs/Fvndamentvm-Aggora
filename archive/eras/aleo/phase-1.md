# Phase 1 — two mechanisms, stated exactly

> ### 📐 Written 2026-09-17 by the Professor, at the founder's request
>
> **This is the reset.** Phase 1 of AGC on Aleo is **two mechanisms and nothing else.**
> Everything the Monero-era plan contained is in [`../archive/eras/monero/`](../monero) and is
> **deferred, not rejected** — see [`reset-2026-09-17.md`](reset-2026-09-17.md) for the
> difference, which matters.
>
> **Epistemic levels are marked and not upgraded by confidence.** `[DECIDED]` is the founder's
> call. `[INHERITED]` carries from the Monero-era design with a citation. `[DERIVED]` is
> my own reasoning. `[OPEN]` is undecided and blocks code.
>
> ⛔ **Nothing here is audited.** `archive/eras/monero/architecture.md` Phase 5's external
> cryptographic review requirement survives this reset completely.

## 0. 🎯 THE END GOAL OF PHASE 1

`[DECIDED 2026-09-17 — the founder: "the FIRST and ONLY priority to optimise in Phase 1"]`

⛔ **Phase 1 is not finished when the three mechanisms work. It is finished when the
mathematics is cheap enough and the throughput is known.** Everything else in this
document — the payout flow, the judges, the CODE — is design that can wait. **These two are
the deliverable:**

> **G-1 — Bound the upkeep.** The worst-case cost of settling demurrage on one spend must be
> **O(1) in the coin's age**, not O(n), and measured in Aleo execution units.
>
> **G-2 — Measure the throughput.** How many AGC spends per second can the chain actually
> sustain, and how many wallets does that support?

### 0.1 🔴 The upkeep problem, quantified — it is in the spec today

`k(n)` is defined (§4.1) as **repeated integer multiply-and-floor, one step per epoch.**
That is **O(n) in the coin's age.**

| A coin untouched for | steps to settle one spend | value it retains |
|---|---|---|
| 1 year | 12 | 94.16% |
| 10 years | 120 | 54.80% |
| 30 years | 360 | 16.46% |
| **worst case** | **7,909** (659 years) | 0 — `k` floors to zero and stays there |

`[COMPUTED 2026-09-18 by reference/phase1-math, flat 995/1000 at 2^64 — §4.2.]` ⚠️ **Until
2026-09-18 this table used the piecewise schedule (worst case 2,036 steps).** Its 1-year row
then read 94.2%, which was already the *flat* figure — under the surcharge it was 85.96%.
**A pre-existing error, recorded here rather than silently absorbed.**

📐 **The flat rate makes the worst case longer (7,909 steps, not 2,036) — which only
strengthens the case for the table.** The table's cost is one read at any length.

⛔ **And the cost is worst exactly where the mechanism is pointed.** Demurrage exists to
charge coins that sit still. **The longer a coin has sat — the more demurrage it owes, the
more the design wants it moved — the more it costs the chain to settle.** The upkeep is
perversely proportional to the thing being taxed.

### 0.2 ⚠️ You cannot simply compute it faster. The floor does not commute.

**The obvious optimisation is exponentiation by squaring** — `k(n)` looks like
`995^n · 2^64 / 1000^n`, which is O(log n) instead of O(n). ⛔ **It gives a
different number.**

Because the rule floors **at every step**, and flooring does not survive regrouping:

| n | stepwise floor (the rule) | one floor at the end | difference |
|---|---|---|---|
| 12 | 17369874933117515515 | 17369874933117515522 | 7 |
| 60 | 13655404434390244280 | 13655404434390244310 | 30 |
| 120 | 10108562764337550217 | 10108562764337550263 | 46 |
| 240 | 5539353760872289034 | 5539353760872289103 | 69 |

`[COMPUTED 2026-09-18, flat schedule, exact big-integer arithmetic.]`

📐 **Forty-six parts in 2^64 is about 1.1 × 10⁻¹⁸ — economically nothing, and consensus-wise
a fork.** Two nodes that disagree by one unit disagree about whether a transaction is valid.

⛔ **So the optimisation is not an implementation choice. It is a change to the consensus
rule, and it must be made before genesis.** That is the single most important sentence in
this document for anyone about to write Leo.

### 0.3 Three ways out, and the one I would take

| | Approach | Cost per spend | What it costs you |
|---|---|---|---|
| **A** | Keep the stepwise rule, cap `n` at `N_MAX` | **O(n)**, bounded at `N_MAX` | Nothing changes mathematically, but the worst case is still hundreds of steps and the cap is a new frozen constant. |
| **B** | Redefine as a single floor at the end | O(log n) *multiplications* | ⚠️ **Probably worse in practice** — `995^7909` is a ~79,000-bit integer, so the multiplications are enormous. **O(log n) of a much bigger thing.** |
| **C** | **A genesis-frozen lookup table `k_table[n]`** | ✅ **O(1) — one read** | A frozen table: **9.4 KB for 50 years, 123.6 KB for the entire range to zero** (7,910 entries, seeded once after deploy). |

**My recommendation: C, the table.** `[DERIVED 2026-09-17]` `k(n)` is a **fixed function of
one small public integer** and depends on nothing else — not the amount, not the holder, not
the city. **There is no reason to compute at runtime a value that was knowable at genesis.**
It is deterministic by construction, needs no floating point, no loop and no big integers,
and every validator holds the identical table.

📐 **And the architecture already makes this free, which is the part worth noticing.** §4.1
states that **`n` is PUBLIC** — the coin's age is readable by anyone. **So `k(n)` never needs
to be inside the zero-knowledge proof at all.** The private transition proves `owed` against
a *given* public `k`; `finalize` checks that `k` is the table's entry for `n`. **The
expensive part leaves the circuit entirely, and what remains is one map read.**

✅ **Measured 2026-09-18 on a local chain** (`../archive/experiments/aleo-upkeep/RESULTS.md`): a mapping read costs ~10
arithmetic instructions — not cheap — and **the table still wins at every loop bound: 2,139 µc
per spend against 164,922 for the worst-case loop.**

### 0.4 The throughput arithmetic — where AGC actually stands

`[COMPUTED 2026-09-17 for Aleo]` ⛔ **The housekeeping requirement this section was written
against — 771 tx/s for two billion wallets under monthly refresh
(`archive/eras/monero/Monero-framework-limits.md:778`) — no longer exists.** The refresh was removed on
2026-09-18 (§4.2). **Upkeep traffic is now zero: a holder who does not transact costs the
chain nothing.** Every figure below is commerce.

**Aleo does about 50 TPS** (snarkOS v3.3.1, roadmap 100+), **shared across every program on
the chain.** One month is 2,592,000 seconds, so:

| AGC's share of the chain | slots per spend | wallets at 1 payment/month |
|---|---|---|
| 100% | 1 | **129.6M** |
| 100% | 2 | 64.8M |
| 25% | 1 | 32.4M |
| 25% | 2 | **16.2M** |

📐 **Two things fall straight out of that table, and both are actionable:**
- **Slots-per-spend is a multiplier on everything.** Halving the cost of a spend doubles the
  wallets AGC can serve.
- ⚠️ **The L2 is still required at AGC's target scale — but now for commerce, not upkeep.**
  A billion wallets each making **one payment a month** need **386 tx/s**, 7.7× all of Aleo.
  What changed on 2026-09-18: **that load is people buying things, so it scales with use,
  not with the number of holders.** The earlier claim — *"15× short of the housekeeping
  requirement alone"* — is withdrawn with the housekeeping.
- 📐 **What the L2 would cost is now modelled on measured prices** — `../archive/experiments/aleo-l2-cost/`
  (2026-09-18). **Keeping the data on Aleo floors a payment at ~224–525 µc (≤10× cheaper than
  L1) and needs a quarter to half of Aleo at 1B wallets.** 🔴 **Corrected after measuring the
  prover (`../archive/experiments/aleo-l2-cost/prover/`):** a Leo-built L2 checks at most ~48–384 payments per
  on-chain proof, so even with data off Aleo it costs **~390–920 µc per payment (2–5× cheaper
  than L1), plus ~$0.0008 of proving.** Its operator sees every payment and holds the data.
  Cheaper needs a custom snarkVM circuit.

⚠️ **Note what "129.6M wallets" assumes: that AGC has the entire chain to itself.** It will
not. **The honest planning figure is the 25% row**, and whether even that is available is
something only a real deployment answers.

### 0.5 What "done" looks like for Phase 1

- ✅ **G-1** — the consensus rule for `k(n)` is settled (A, B or C), **the worst-case cost of
  one spend is O(1) or explicitly bounded**, and that cost is **measured in Aleo execution
  units on a real deployment**, not estimated.
- ✅ **G-2** — AGC's sustained spends-per-second is **measured**, and the wallet capacity it
  implies is written down with its assumptions visible.
- ⛔ **Neither is a design question, and neither can be answered by reasoning.** Both end in
  a number from a running chain. **Phase 1 is not done until those two numbers exist.**

---

## 1. The whole of Phase 1

**Mechanism 1 — the annual city deposit.** A fixed sum of AGC is deposited into every
roster city's treasury each year. `[DECIDED 2026-09-17]`

**Mechanism 2 — demurrage routing.** Coins lose value as they sit. When a coin moves, the
lost value is deposited into **one city's treasury, chosen by the holder in their wallet.**
`[DECIDED 2026-09-17]`

**Mechanism 3 — the city payout.** A city's treasury pays an individual **for work, in
stages.** An individual bids on aggora.org; `m` of `N` judges approve; a **CODE** is issued
which the bidder puts in their wallet. **Nothing is released on approval** — the chain pays
out **25%, 50%, 75% and 100% as the work is completed**, against signed progress
attestations the wallet carries from aggora.org. The chain never judges the work.
`[DECIDED 2026-09-17]`

**That is all.** Two inflows, one outflow.

### 📐 AGC is two layers, and Mechanism 3 is the only place they touch

- **The decision layer — aggora.org.** Decides *whether* money should flow, to *whom*, and
  *why*. Holds no money and cannot move any.
- **The economic layer — the Aleo blockchain.** Holds the money. Decides nothing. Enforces
  that the arithmetic is exact and that an approval cannot be reused.

**Two things cross between them, both carried by the user's wallet and neither forgeable by
it:** the **CODE** that creates an award, and the **progress attestations** that release it
in stages (§6.2–§6.4). Mechanisms 1 and 2 live entirely in the economic layer and never
touch aggora.org at all.

## 2. What Phase 1 deliberately does NOT contain

📐 **A boundary only works if it is written down.** Each of these was in the Monero-era
plan and is out of Phase 1 on purpose:

| Not in Phase 1 | What it was | Where it went |
|---|---|---|
| **Blind** authorisation (C-4 / R8) | Approving a destination that cannot be read | Deferred — **the payout itself is IN Phase 1** (§6, Mechanism 3). Only the *blindness* is deferred, and §6.11 names what that costs. |
| **Air** — the surplus drain | A city holding > 5× trailing income drained ~2%/yr to miners | Deferred. Its counterparty was miners; Aleo has none. |
| **Water** — miners → cities | Freshly mined coins paid demurrage, redistributed equally | Deferred. Same missing counterparty, and Mechanism 2 covers the intent directly. |
| **Fire** — the Foundation | 50M AGC every 5 years into an independent entity | Deferred. `archive/eras/monero/Fire-as-a-mechanism-for-Foundation.md` holds Jean's F-8 closure; it is not lost. |
| **Proving where a user lives** | `city-tag`, the OR-proof over the roster, W1's whole cost problem | ⛔ **Gone, not deferred.** Mechanism 2 has the holder *declare* a city; there is no location claim left to prove. See §4.4. |
| **Treasury demurrage** | Treasury balances themselves decayed at 0.5%/mo | ⛔ **Must be OFF in Phase 1.** See §5.3 — **not** because there is no outflow (there is), but because the decayed value would have **no recipient**. |

## 3. Mechanism 1 — the annual city deposit

### 3.1 The amount

**10,512 AGC per city per year**, a constant, identical for every roster city.
`[INHERITED — archive/eras/monero/Earth-as-a-mechanism.md §0A: "A city's Earth income is FIXED at
10,512 AGC/yr, forever, and does not depend on N"]`

⚠️ **The number carries forward; its justification does not, and this is `[OPEN]`.**
10,512 was derived as `157,680,000 ÷ 15,000`, where 157,680,000 was *one year of Monero's
tail emission* — 600 AGC/block × 262,800 blocks/yr. **On Aleo there is no block reward and
no tail, so that derivation is vacant.** The value is now an arbitrary constant wearing a
dead justification. **It needs an independent one before genesis, or a new value.** See
[`phase-1-open-questions.md`](phase-1-open-questions.md) Q1.

**Per epoch:** with a monthly epoch, `10,512 ÷ 12 = 876 AGC/city/month`, exactly. `[DERIVED]`
No remainder, no rounding, no accumulated drift. **That divisibility is worth preserving
if the annual figure is ever revised.**

### 3.2 The city's public accounts — two monotonic counters

`[INHERITED — archive/eras/monero/AGC-core-requirements.md:172, R-6: "Two monotonic public counters per
city: cumulative inflow and cumulative outflow"]`

⛔ **A city does not have a balance. It has two counters that only ever go up, and the
balance is derived.**

```
// ─── state, all of it public and readable by anyone ───
admission_epoch[city] : u32      // WRITE-ONCE, set when the city joins the roster
demurrage_in[city]    : u128     // monotonic. Mechanism 2 adds to it
outflow[city]         : u128     // monotonic. Mechanism 3 adds to it

// ─── derived, stored nowhere ───
deposit_in(city) = (epoch_now - admission_epoch[city]) * DEPOSIT_PER_CITY_PER_EPOCH
inflow(city)     = deposit_in(city) + demurrage_in[city]
available(city)  = inflow(city) - outflow[city]
```

📐 **Why two rising counters rather than one balance, and it is not bookkeeping taste:**

- ⛔ **A decrementing balance has an underflow bug class that monotonic counters do not
  have.** `treasury[city] -= amount` is wrong if the sufficiency check is ever skipped,
  reordered, or wrong by one; `outflow[city] += amount` after checking
  `outflow + amount ≤ inflow` **cannot go negative because nothing ever subtracts.**
- **They are the city's public accounts.** Anyone can read total-ever-received and
  total-ever-paid, for any city, forever. **For a civic treasury that is the point, not a
  side effect.**
- **A balance is derived, so it cannot diverge from its own history.** Storing it separately
  creates two sources of truth for one fact.
- **`R-14` is stated directly on the counters** (§6.3), so the invariant and the
  implementation are the same expression rather than two that have to be kept in agreement.

### 3.3 ✅ Mechanism 1 needs no transaction at all

`[DERIVED 2026-09-17 — this fell out of the counter framing and is a real simplification]`

**`deposit_in(city)` is a pure function of the current epoch.** Nothing is claimed, nothing
is swept, no roster is iterated, and **no transaction is ever required for a city to receive
its deposit.** The money is simply there, computed on demand, growing every epoch.

⛔ **This replaces the claim-and-`last_claim_epoch` design in the first draft of this
document.** That version needed a claim transaction per city and a second mutable mapping.
**Both are gone.** Three mappings, one of them write-once, and Mechanism 1 has no
transaction type of its own.

### 3.4 ⚠️ Two traps in the deposit formula

**Trap 1 — a city admitted later must not receive a windfall.** The roster is grow-only by
hard fork `[INHERITED]`. If a city added in year 8 has `admission_epoch = 0`, its first
payout can draw **eight years of deposits it was never entitled to.**

⛔ **`admission_epoch[city]` is set on admission and never changed.** Making it **write-once,
and part of the roster record itself**, is what makes the windfall structurally impossible
rather than merely avoided — **a default of zero is the natural thing to write and it is a
silent mint.**

**Trap 2 — the formula silently assumes the rate has never changed.**
`(epoch_now - admission_epoch) * DEPOSIT_PER_CITY_PER_EPOCH` is only correct if that
constant has held for the city's whole life. ⛔ **If it is ever altered by hard fork, every
city's entire history is retroactively recomputed at the new rate** — a mechanical rewrite
of the money supply, with no transaction and no record of it happening.

**If the rate must ever change, it cannot change in place.** It needs a checkpoint — freeze
each city's accrued-to-date at the fork, and accrue forward from there at the new rate.
`[DERIVED]` See [`phase-1-open-questions.md`](phase-1-open-questions.md) Q14.

### 3.5 Where the money comes from, and when it is minted

The program mints it. `[DERIVED]` **This is the line that closes the hole that blocked
everything:** Mechanism 1 needs an issuer, not a miner, and an Aleo program can mint its own
token.

⚠️ **But §3.3 changes *when*, and the consequence is worth stating.** `deposit_in(city)` is a
formula, so **no coin is created when a deposit accrues.** Only Mechanism 2's demurrage puts
real coins into a city's counters; the deposit is an **entitlement**. So when a city pays
out, the program mints whatever part of the payment the demurrage inflow does not cover.

📐 **Mint at payout, not at accrual.** `[DERIVED — recommendation, Q15]`
- **Supply grows only when a city actually delivers value.** An entitlement nobody spends
  never inflates anything.
- **It needs no per-city transaction**, which is the whole benefit of §3.3.
- ⚠️ **The cost, and someone will trip on it: AGC's circulating supply is smaller than the
  sum of all city entitlements.** Those are two different quantities and both are public.
  **Whoever writes the supply figures must say which one they mean.**

`[OPEN]` The minting authority's exact shape — bounded so that no party can raise it — is
Q3, and it bears directly on **I-8**.

## 4. Mechanism 2 — demurrage routing

### 4.1 The decay, exactly

⛔ **Integer arithmetic only. Never a float, never `powf`, never `0.995^months` evaluated in
floating point.** `powf` disagrees across compilers and would fork the chain.
`[INHERITED — archive/eras/monero/architecture.md §3.5.1]`

```
n = epoch_now - coin.epoch_stamp                  // the coin's own age, PUBLIC

k(n) = floor( (995/1000)^n · 2^64 )
                              ↑ repeated integer multiply-and-shift

RULE:  owed · 2^64  >=  a · (2^64 - k(n))
```

where `a` is the coin's amount and `k` is a public scalar anyone can derive from the public
age. `[INHERITED — archive/eras/monero/architecture.md §3.5.1, verbatim]`

⛔ **`slack = owed·2^64 − a·(2^64 − k)` MUST be deterministic — always the minimum.**
Otherwise two honest nodes compute different owed amounts and the chain forks.

### 4.2 The rate is FLAT — 0.5% per month at every age. No surcharge, no refresh.

`[DECIDED 2026-09-18 — the founder]` **`995/1000` every epoch, for a coin of any age.** The 2%/month
dormancy surcharge after epoch 6 (decided 2026-08-15, boundary moved 2026-08-28) is
**removed**, and with it the monthly refresh (`archive/eras/monero/architecture.md` §3.2(3), §3.5).

**Why — and it is not simplification:** the refresh was the upkeep. Under monthly refresh, a
billion wallets need **386 tx/s of housekeeping alone** — 7.7× all of Aleo — before anyone
buys anything, and every one of those transactions is a fee the holder pays just to keep
holding. **The founder's decision: the upkeep goes to zero.**

📐 **And zero upkeep REQUIRES a flat rate. This is the law that forced the surcharge out:**
*any decay rate that rises with age pays the holder to reset the age, a self-send resets it,
and on Aleo a self-send cannot be told apart from a payment — so it cannot be forbidden.*
Measured on 1 AGC over 12 months `[COMPUTED 2026-09-18]`:

| | hold | self-send every 6 months |
|---|---|---|
| with the surcharge | 14.04% owed | **5.84% owed** — a self-send saves 8.2% a year, so every wallet automates it (~64 tx/s at 1B) |
| **flat 0.5%** | 5.8377% owed | 5.8377% owed (+1 unit of rounding) — **a refresh gains nothing, so nobody makes one** |

`reference/phase1-math` test `a_refresh_never_saves_the_holder_anything` holds this as an
invariant, and **fails on the first case if the surcharge is put back** (verified).

**What was given up, deliberately:**
- **The extra push on long-dormant value.** A year-long hold now loses ~5.8%, not ~14%. The
  surcharge's purpose was circulation; ⚠️ note that a self-send never circulated anything
  either — it paid the stamp and reset the clock.
- **The Wörgl rhythm.** A city receives a coin's demurrage **when that coin next moves** —
  in lumps, not monthly. `[DECIDED 2026-09-18 — the founder: "it is okay, whenever the demurrage
  value arrives to the city."]` The amount owed is exact either way; only the timing changed.
  ⚠️ **A coin whose keys are lost never moves, so its demurrage never arrives.**
- ⬜ **For the Adversary:** with no refresh, spends no longer share a uniform age of ~1. The
  public age per spend (§5.1) now varies widely and says how long the holder kept the coin.
  **The uniformity argument of `archive/eras/monero/deanonymization-review.md` (D-1, J-16) needs
  re-rating against this.**

`reference/phase1-math` implements the flat rule. ⚠️ **The Monero-era prototype in the old
repo also has `STEP_NUM = 995` — it now matches on the rate, and is still stale on scale
(`1e18`, not `2^64`). Still not a porting source.**

### 4.3 Lazy, not swept

**Decay is computed when a coin moves, never by a background sweep.**
`[INHERITED — archive/eras/monero/How-to-implement-demurrage-to-the-cities.md §1, the founder's own logic,
with the Cryptographer's six corrections]`

Nothing ever walks the set of coins or the set of treasuries. A spend computes its own
`owed` from its own public age and credits **one** city.

### 4.4 The city is chosen by the holder

`[DECIDED 2026-09-17]` The wallet designates a city; the peel-off credits that city's
inflow counter:

```
demurrage_in[chosen_city] += owed        // monotonic, §3.2
```

⚠️ **Mechanism 2 is the only source of *real coins* in a city's counters.** The deposit
(§3.5) is an entitlement the program mints at payout; demurrage is value that already
exists and is being moved. **Both feed `inflow(city)`, and they are not the same kind of
thing** — anyone reporting on a city's finances should be able to see which is which, and
the two counters make that readable.

- **The chosen city MUST be on the roster.** The chain cannot pay a place it cannot
  enumerate. `[DERIVED]`
- **The choice is free and revisable** — it is a wallet setting, not a claim about the
  holder. `[DERIVED]`
- `[OPEN]` **Per-spend or per-wallet-default?** Q4.

📐 **This is what made W1 disappear.** The old design had to prove a user belonged to a
city *without revealing which* — that requirement generated the roster OR-proof, its
937 KB/output proof size and its 75 ms/output verify floor. **A declared city needs no
proof, because it asserts nothing.** The cost did not get optimised away; **the statement
being proved stopped existing.**

### 4.5 What the wallet shows — the user always sees the truth, with no transaction

`[DECIDED 2026-09-18 — the founder]` **Lazy settlement is not permission to show a false balance.**
Demurrage is *settled* on spend, but it *accrues* every month, and the wallet must show it:

- **At all times:** for every coin, the value the holder actually owns today —
  `spendable(a, k(n)) = a − owed`, where `n` is the coin's age at the current epoch.
- **When sending:** before confirming, *"you own X; this transaction routes Y to demurrage
  for city C."*

✅ **This is exact, not an estimate.** `k(n)` depends only on the coin's public age and the
public epoch, and `owed` is the deterministic minimum (§4.1) — **the wallet computes the same
integer the chain will charge.** It needs no transaction, no network fee and no refresh.

`[INHERITED principle — archive/eras/monero/architecture.md:278: the wallet's demurrage figures are
computed locally, "information, never entitlement," and never an input to consensus.]`

## 5. What is public, and the three consequences

### 5.1 Public per spend

On Aleo the private half (`transition`) runs client-side; the public half (`finalize`) runs
on-chain and is the only place mappings change. `[VERIFIED — snarkVM source, 2026-09-12]`
So per spend, the chain publishes: **the destination city, the amount owed, and the coin's
epoch age.** The holder's identity and the coin's history stay private.

`[INHERITED]` This is **parity with the post-H-5 Monero design, not a regression** — AGC
had already conceded per-transaction destination privacy. See
`archive/eras/monero/amount-privacy-trilemma.md`.

**And the aggregate is public by design, not by concession.** Anyone can read any city's
`demurrage_in`, `outflow` and derived `available` at any time, for every city, forever
(§3.2). ⚠️ **Note what changed from the old plan:** `archive/eras/monero/city-treasury.md` §3.3 tried to
publish per-city inflow **only in aggregate on a 5-day grid**, so a single deposit's
destination stayed hidden among others. **Phase 1 publishes per transaction.** That is the
same concession recorded in §5.1 above, and the counters are what a city, a journalist or an
auditor actually reads.

### 5.2 ⚠️ The chosen city is a linkability hint, and it cuts both ways

**A holder who always designates city C is followable by that choice across spends.**
`[DERIVED 2026-09-17]`

**But the field is weaker evidence than what it replaced.** It says *"this person chose
C"*, not *"this person lives in C"*. A declared city is deniable; a proven one is not. **On
the deanonymization axis this reset is a net improvement, not a cost.**

⛔ **The tension that has no clean answer: rotating your city protects your privacy and
starves the city you actually care about.** Recorded, not solved. It is a genuine cost of
letting the holder choose, and `archive/eras/monero/deanonymization-review.md`'s D-1…D-8 all need
re-rating against this much smaller surface.

### 5.3 ⛔ Treasury balances must NOT decay in Phase 1

`[DERIVED 2026-09-17 — this is a decision Phase 1 cannot avoid making]`

In the Monero-era design, treasury balances paid demurrage too, and that decay funded Air
and Fire, flowing to miners. **Phase 1 has no miners.** A decaying treasury would therefore
lose value **to nobody** — coins destroyed for no purpose.

**So: treasury balances are exempt from demurrage in Phase 1.** Held coins decay; a city's
treasury does not. `[DERIVED — the conclusion holds, on one argument only: there is no
recipient.]`

⚠️ **This conclusion survived a change that falsified my first argument for it, and the
difference is worth recording.** I first wrote that a treasury *cannot spend*, so charging
it would confiscate value over a lock Phase 1 itself imposed. **With Mechanism 3 a treasury
CAN spend, so that argument is gone.** What remains is the narrower one: the decayed value
has nowhere to go.

⛔ **Which leaves a real gap, and it should not be dressed up as a decision.** Air existed
precisely to drain the surplus of a city that **has** spent and holds more than 5× its
trailing income — the old design did treat *that* as hoarding, and was right to.
**Phase 1 has no anti-hoarding mechanism for a treasury at all.** A city may accumulate
without limit and is charged nothing for it. **That is an accepted cost of the reset, not a
problem the reset solved.** See [`phase-1-open-questions.md`](phase-1-open-questions.md) Q8.

## 6. Mechanism 3 — the city payout, across two layers

`[DECIDED 2026-09-17]` **A city's treasury pays out to an individual. The decision is made
on aggora.org; the payment is released by the chain.**

### 6.1 The architecture: two layers, one narrow interface

📐 **AGC is two systems, not one, and the whole design rests on where the line between them
falls.**

| | **Decision layer** | **Economic layer** |
|---|---|---|
| **What it is** | **aggora.org** | the Aleo blockchain |
| **What it decides** | *whether* money should flow, to *whom*, and *why* | *nothing* |
| **What it enforces** | nothing about money | that the arithmetic is exact and unrepeatable |
| **Who acts** | **m of N judges** approve | validators re-execute `finalize` |
| **What it produces** | a **CODE**, then **progress attestations** (§6.4) | a released tranche |

```
        DECISION LAYER — aggora.org
        ┌──────────────────────────────────────────────┐
        │  an individual BIDS for work in city C       │
        │                    │                         │
        │        m of N judges APPROVE                 │
        │                    │                         │
        │        a CODE is issued to the bidder        │
        │                    │                         │
        │  …work proceeds. progress is recorded:       │
        │        25% → 50% → 75% → 100%                │
        └────────┬──────────────────────┬──────────────┘
                 │ CODE                 │ signed PROGRESS
                 │ (into the wallet)    │ attestations
                 │                      │  ── the wallet carries both; it
                 ▼                      ▼     cannot forge either ──
        ECONOMIC LAYER — Aleo
        ┌──────────────────────────────────────────────┐
        │  register: AWARD{city, total, recipient,     │
        │            schedule}   progress = 0          │
        │            ⛔ NOTHING RELEASED YET            │
        │                                              │
        │  per attestation:                            │
        │    bps > progress[code]?      (ratchet)      │
        │    due = total*bps/10000 - released[code]    │
        │    outflow[C] + due <= inflow(C)?    (R-14)  │
        │         ↓ or reject                          │
        │    outflow[C] += due   ·   progress = bps    │
        │    due → recipient                           │
        └──────────────────────────────────────────────┘
```

⛔ **The consequence, and it is the most important sentence in this document.** The chain
cannot see the case, the evidence, the deliberation, or the reason. **It sees m signatures.**
So **every guarantee about *why* money moved lives entirely in the decision layer and is not
protected by consensus.** An honest m-of-N can authorise a fraudulent payout and the chain
will execute it faithfully.

**What consensus does guarantee, unconditionally and regardless of how aggora.org behaves:**
a city can never pay more than it holds, never pay twice on one approval, and never be paid
out by anyone but its own judges. **That is the whole of the economic layer's job, and it is
worth having precisely because it is narrow.**

### 6.2 The lifecycle: bid, approve, CODE, drawdown

`[DECIDED 2026-09-17]` **A payout is not one event. It is an award that is drawn down as
work is completed.**

```
 ON aggora.org                          ON the chain
 ─────────────                          ────────────
 1. an individual BIDS for work
    in city C

 2. m of N judges deliberate
    and APPROVE
         │
 3. a CODE is generated  ─────────────▶ 4. the holder registers the CODE.
    and given to the bidder               An AWARD record is created:
    (they put it in their wallet)         city, total, recipient, progress = 0
                                          ⛔ NOTHING IS RELEASED YET

 5. work proceeds. aggora.org  ────────▶ 6. the chain releases the tranche
    records progress: 25%,                 due at that progress, and
    then 50%, 75%, 100%                    ratchets `progress` upward
```

⚠️ **The whole award is never released on approval.** Approval creates an entitlement;
**completed work releases money.** That is the property that makes this different from
everything I specified in the first draft of this section.

### 6.3 ⛔ The chain cannot read a website. What actually crosses.

📐 **This is the single most important implementation fact in Mechanism 3, and it is easy to
write a specification that quietly assumes the impossible.** *"The blockchain reads the
progress of the work on aggora.org"* describes the **intent** correctly and cannot be built
literally: **no blockchain can fetch a URL.** A validator re-executing `finalize` must reach
the same answer as every other validator, and an HTTP request cannot guarantee that.

**What makes the intent real is that the progress arrives *carried by the user*, signed.**
the founder's own phrasing already contains the mechanism — *"when synchronized with wallet,
confirms it with aggora.org"*:

1. The wallet **synchronises with aggora.org** and fetches a **signed progress attestation**
   for its CODE.
2. The wallet **submits that attestation to the chain**.
3. The chain **verifies the signature** and releases the tranche.

⛔ **So the chain never trusts the wallet, and never contacts aggora.org.** It verifies a
signature over a statement the decision layer authored. **The user carries the message; they
cannot forge it.** ✅ **And this needs no oracle, no bridge, and no external call** — which
is why it is worth stating explicitly, before someone designs one.

### 6.4 The two objects

`[DERIVED 2026-09-17 — the shapes follow from §6.2; the field lists are mine and are the
thing most worth reviewing]`

**The CODE / award approval** — produced once, on approval:

```
Award {
    code       : field       // the CODE the bidder puts in their wallet
    city       : CityId      // which treasury pays. MUST be on the roster
    total      : u128        // the full award. NOT released on approval
    recipient  : <see §6.7>  // who is paid
    schedule   : [2500, 5000, 7500, 10000]   // basis points
    expiry     : u32         // epoch after which an un-progressed award lapses
}
```

**The progress attestation** — produced once per milestone:

```
Progress {
    code       : field       // ⛔ MUST bind to this award, see below
    bps        : u16         // 2500 | 5000 | 7500 | 10000
    epoch      : u32         // when attested
}
```

Each is signed by the decision layer over a digest of **every** field.

⚠️ **The one thing from my first draft that carries over unchanged, because it is the same
class of error:** the digest must cover **every** field of both objects. Sign `bps` but not
`code` and a 100% attestation for one award releases a different one. Sign `total` but not
`recipient` and an intercepted award is redirected. **Each omission is a total compromise and
each looks harmless alone.**

### 6.5 ⚠️ Progress must ratchet. A "used" flag is the wrong shape.

⛔ **My first draft had a single-use nonce. That is wrong here** — a release happens **four
times** against one award, so "used / not used" cannot express the state.

```
progress[code] : u16 = 0        // monotonic, on-chain

on Progress(code, bps):
    require bps > progress[code]            // ⛔ strictly greater. Not >=
    due = total * bps / 10000 - released[code]
    require outflow[city] + due <= inflow(city)      // R-14, per release
    outflow[city]  += due
    released[code] += due
    progress[code]  = bps
```

📐 **Two subtleties in five lines, both of which break silently if missed:**

- **`bps > progress`, strictly.** Otherwise a replayed 50% attestation pays twice — and an
  attestation is a public object the moment it is used once. **This is the replay guard, and
  it is a ratchet rather than a flag.** ⚠️ **It also means a *downward* attestation is
  rejected, so aggora.org cannot walk progress back on-chain** — see Q18.
- **`due` is computed from the total, never by adding up tranches.**
  `total * bps / 10000 - released` is **self-correcting**: every rounding loss from earlier
  tranches is recovered by the next one, and **the 100% milestone pays out exactly `total`
  with no dust left behind.** Summing four separate 25% slices does not, and the error is
  invisible until someone audits a city's books against its awards.

### 6.6 🔴 Milestones create an over-commitment problem a one-shot payout does not have

`[DERIVED 2026-09-17 — this is the most consequential thing the drawdown design introduces,
and nothing in archive/eras/monero/ addresses it]`

**R-14 is checked per release (§6.5), not at approval. So a city can approve more than it
can pay.** Three awards of 100,000 each against a treasury holding 150,000: all three are
approved honestly, work starts on all three, and **the third bidder completes their work and
cannot be paid.**

⛔ **Work already done, and no money. That is the one failure mode that damages the thing
AGC exists for** — a city treasury that funds civic work loses its credibility the first
time it defaults on completed work, and no arithmetic invariant prevents it.

**Two ways out, and both cost something:**

| | How | What it costs |
|---|---|---|
| **Encumber at approval** | `committed[city] += total` at registration; require `outflow + committed + due ≤ inflow` | **A stalled award locks funds forever** unless it can lapse, so `expiry` stops being hygiene and becomes load-bearing — and a cancellation path is required. |
| **Check at release only** | what §6.5 does today | **Cheap, simple, and lets a city default on completed work.** |

**My recommendation: encumber at approval, and make `expiry` release the encumbrance.**
`[DERIVED]` **The failure it prevents is unrecoverable and reputational; the failure it
introduces is recoverable and administrative.** Q17.

### 6.7 What is the recipient, and who can claim? `[OPEN]`

⚠️ **The CODE sits in a wallet, which makes it look like a bearer instrument, and that
decides both the privacy and the loss behaviour.**

- **Bearer CODE** (award binds to a commitment; whoever opens it claims): ✅ the recipient
  stays **private across all four tranches**, which preserves **I-3** far better than a named
  address. ⛔ **But a lost wallet is lost money, with no recovery** — and `I-6` means there is
  no key anywhere that can fix it.
- **Named address** (award binds to an Aleo address): ✅ recoverable in the sense that the
  award is tied to an identity the judges can re-issue to. ⛔ **The chain publishes the link
  between city, award and recipient**, across four transactions spread over the life of the
  work — **strictly more linkable than a one-shot payout was.**

**No recommendation — this is a values question, not a technical one**, and it trades a
privacy invariant against irrecoverable user loss. ⬜ **the founder's call, and Jean should see the
linkability side.** Q19.

⛔ **What is public either way:** the city, the award total, the schedule, and each release
with its `bps`. **A city's awards and their progress are a public record.** For a civic
treasury that is likely correct — but it is a decision, and §5.1's concession is what makes
it acceptable.

### 6.8 ⚠️ Where the m-of-N actually happens — and what that costs

**Correction to my earlier draft.** I specified the chain verifying `m` distinct judge
signatures. **In the design as described, the m-of-N is a procedure *on aggora.org*:** the
judges deliberate and approve there, and what reaches the chain is **a CODE and, later,
progress attestations.**

⛔ **The consequence has to be said plainly, because it is the largest trust question in
Phase 1.** If the chain verifies only *aggora.org's* signature, then **aggora.org can issue
an award against any city's treasury, to anyone, including itself.** The m-of-N is then a
policy aggora.org applies to itself, not a constraint the chain enforces.

⚠️ **And that is the design `archive/eras/monero/` explicitly resolved against.**
`[INHERITED — G5, RESOLVED 2026-08-10; archive/eras/monero/city-treasury.md:883: "the verifiers sign,
not the platform"; Social_layer_Aggora_Requirements.md §152: "the platform cannot forge a
payout"]`

**The reconciliation is small and preserves everything:** let the CODE carry the judges'
`m`-of-`N` signatures rather than aggora.org's, and have the chain verify **those**. **The
user experience is identical** — they still receive one CODE and paste it into a wallet, it
is just a slightly larger string. **aggora.org stays the place deliberation happens, and
stops being the thing the money trusts.**

📐 **Under that reconciliation my "distinct keys" point applies again, and only then:** if
the chain ever counts `m` signatures, it must require `m` **distinct** public keys from
`judges[city]`, or one key presented twice reduces m-of-N to 1-of-N. **Recorded here because
it is a real trap in the alternative, not because it is a requirement of the design as
described.** Q16 — and it is the question I would put first.

### 6.9 ⛔ Phase 1 has no clawback

`[DERIVED]` **If work is found fraudulent after 75% has been released, the money is gone.**
Nothing in Phase 1 can reverse a release, and `I-6` guarantees there is no key that could.

**Stated rather than solved, because the alternatives are worse than the problem:** a
reversal power is a seizure power, and whoever holds it holds every recipient's funds.
**The mitigation available in Phase 1 is the drawdown itself** — progress-gated release
means fraud is caught with at most one tranche lost, not the whole award. ⚠️ **Which is an
argument for more milestones rather than fewer, and worth weighing against the transaction
cost of each.**

### 6.10 ⛔ The judge registry belongs ON the chain, not on aggora.org

`[DERIVED 2026-09-17 — a recommendation, and the reason matters more than the conclusion]`

The chain cannot verify m-of-N without knowing N's public keys, so there must be a
`judges[city] → {pubkeys, m}` mapping. **Where it lives decides what happens when
aggora.org is unavailable** — and for a currency meant to survive hostile attention, that
is not a hypothetical.

- **Registry on-chain:** aggora.org is **purely deliberative**. If it is seized, blocked or
  simply goes down, existing judges can still sign and cities can still pay. Only *new*
  deliberation stops. **The treasuries never freeze.**
- **Registry off-chain:** aggora.org becomes a **liveness dependency for every city's
  ability to spend.** Taking it down freezes every treasury in the system.

**Put it on-chain.** ⚠️ Then how a city's judge set is *changed* becomes an on-chain
question with its own authorisation problem — probably the existing judges signing a
rotation, which fails if they are lost. **That is Q10, and it is Phase 1's largest risk.**

### 6.11 What Phase 1 defers, and what the deferral costs

**Deferred: the blindness.** `archive/eras/monero/AGC-core-requirements.md` **C-4** specifies
*threshold **blind** signatures — the platform signs a destination it cannot read*, flagged
there as *"the hardest of the four. Research-adjacent, and may still need outside help."*
**Phase 1 uses plain signatures over a visible digest.**

**What Aleo returns for free, and it is more than I expected:** the recipient is paid into a
**private record**, so the chain publishes city and amount but **not the recipient.**
`[DERIVED]` **The on-chain link is hidden with no blind signature at all.**

⛔ **What is genuinely lost, named rather than glossed:**
- **The m judges know who was paid.** They adjudicated the case; they must. **That is not a
  leak, it is the mechanism** — anonymity here is from the chain and the public, never from
  the judges.
- **aggora.org can correlate.** It hosted the deliberation. **`I-3` and `R-12` are weaker
  for payouts than the old design intended**, and blind signatures were the intended fix.
- **Timing correlates.** If the recipient submits their own authorisation, the transaction
  links to the off-chain decision.

### 6.12 ⚠️ Are "judges" the same body as `archive/eras/monero/`'s verifiers? `[OPEN]`

**I inherited the threshold from a resolved gate, and the roles may not be identical.**
`[INHERITED — G5 RESOLVED 2026-08-10; archive/eras/monero/city-treasury.md:883: "the verifiers sign,
not the platform"; 5-of-8 of 8 drawn members, quorum of 20 tenured members]`

- **What carries cleanly and must not be reversed:** ⛔ **the approvers sign, aggora.org
  does not.** The obvious simplification — *"aggora.org signs"* — is one check instead of m,
  and it hands a single service unilateral authority over every treasury in the system.
  **That is exactly what G5 was resolved against. The threshold is not complexity to trim;
  it is the entire reason the decision layer is not a bank.**
- ⚠️ **What may differ:** `archive/eras/monero/`'s verifiers were **8 drawn per payout to review claimed
  work**. *Judges adjudicating how money should flow* reads like a **standing panel**, which
  is a different body with a different attack surface — capture becomes durable rather than
  per-case. **`m` and `N` are written generically above for this reason.** 5-of-8 is the
  inherited value, not a decision restated. Q13.

### 6.13 ✅ The bootstrap trap that used to bite here cannot any more

⚠️ **Worth recording, because it was a real bug the reset fixed by accident.** The old design
gated a city's *income* on having a spending quorum — **20 tenured members, the 20th with
≥ 3 months' tenure** (`archive/eras/monero/city-treasury.md` §1464). ⛔ **At genesis nobody has tenure,
so every city failed and 100% of the mint went to miners.**

**Phase 1 cannot reproduce it, because Mechanism 1 is unconditional.** A city accrues from
day one whether or not it has judges. **The quorum now gates only spending**, so a young
city is *accumulating*, not starved, and the money is waiting for it.

### 6.14 Where G7 stands — a correction to my own earlier claim

⚠️ **I wrote earlier that three of G7's four problems left Phase 1's scope. With Mechanism 3
in, that was too strong. The honest count is two and a half.**
`[DERIVED, candidate — needs the Cryptographer and the Adversary]`

- **W1 — OR-proof composition: GONE**, and unaffected by Mechanism 3. §4.4.
- **R9 — the range-proof dependency: GONE** with the base change.
- **R8 / C-4: PARTIALLY BACK.** The *threshold* is in Phase 1; only the *blindness* is
  deferred. **What left scope is one property, not the mechanism.**
- **G14 — grinding-resistant entropy: probably out, less certainly than I said.** If judges
  are **drawn** rather than standing, a draw needs randomness — and **if that draw happens
  on-chain, G14 returns in full.** Q11 and Q13 decide this together.

⛔ **The audit requirement is untouched.** The risk is concentrated in **I-9** — an
under-constrained Leo circuit — plus a signature-scope check (§6.2) and a replay guard
(§6.4), which are precisely what a real reviewer looks at first.

## 7. Invariants Phase 1 must not break

Carried from [`../archive/eras/monero/AGC-core-requirements.md`](../monero/AGC-core-requirements.md),
the document written to outlive exactly this kind of change:

| | Invariant | Status under Phase 1 |
|---|---|---|
| **I-3** | The platform learns nothing about who a holder is | ✅ Held. The declared city says nothing about identity (§5.2). |
| **I-6** | A treasury has no key | ✅ Held by construction — an Aleo program has no key. **Judges authorise; they never custody.** |
| **I-8** | No privileged party | 🔴 **At risk twice.** Aleo's permanent upgrade constructor (Q3), **and aggora.org as the body that decides who becomes a judge** — it cannot move money (§6.1) but it does gate a city's ability to spend. Q12. |
| **I-9** | No under-constrained proof | 🔴 **The primary risk.** §6.6. |
| **R-1/R-2** | Demurrage is exact and integer-only | ✅ Specified, §4.1. |
| **R-6** | **Two monotonic public counters per city** — cumulative inflow and cumulative outflow | ✅ Specified, §3.2. `u128`, native on Aleo. ⚠️ **The first draft of this document collapsed them into one decrementing balance. That was wrong** — it broke R-6 and reintroduced an underflow class that monotonic counters do not have. |
| **R-14** | `cumulative_outflow + release ≤ cumulative_inflow`, in public integers | ✅ Enforced in `finalize`, §6.3 check 5, **as an expression over R-6's counters rather than a separate balance** — so the invariant and the implementation are the same statement. **The one guarantee that holds no matter how the decision layer behaves.** |
| **R-12** | A payout is unlinkable to its approval | ⚠️ **Weakened deliberately.** Hidden from the chain and the public; **not** from the judges or aggora.org. §6.11. |
| **equal mint** | Every city receives the same | ✅ Mechanism 1 is a per-city constant and does not depend on `N` (§3.1). |

⚠️ **Mechanism 2 is NOT equal and is not meant to be.** It follows holders' choices, so a
popular city receives more. **The equal-mint promise lives entirely in Mechanism 1.** That
division of labour should be stated wherever the purpose is stated, or the two will be
confused. Q5.
