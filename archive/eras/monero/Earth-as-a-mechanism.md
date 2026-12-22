# Earth — the permanent equal mint to every city on the roster

> 🜁 **Aleo base change (2026-09-17):** read [`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) before acting on anything here — it is the canonical register of what the move off Monero preserved and what it broke.
>
> 🔴 **The mint survives; its counterparty does not.** There is no block reward on Aleo for `X` to mint alongside.

> ⛔ **Ideas this document rejected live in [`rejected-ideas.md`](rejected-ideas.md)** — the reasoning that killed each one, so none is re-proposed without it.

> ### 🜃 Named `Earth` 2026-08-22 *(this mechanism was `Sun` for part of that day, and only `X` before it)*
>
> **`X` had no name.** It was referred to by the letter that denotes its amount, which
> is why `architecture.md` §10.4 is titled *"`X` — a permanent city stream"* and why
> nothing in the corpus reads as a mechanism. **The mechanism is `Earth`.**
>
> ⚠️ **`Earth` has named three earlier things and this is the fourth — do not trust a
> bare `Earth` from before 2026-08-22.** It named the treasury drain (→ `Air`), then
> briefly the miner→city redistribution (→ [`Water`](Water-as-a-mechanism.md)), then
> the dormant-city reclaim now removed ([`rejected-ideas.md` EARTH-1](rejected-ideas.md#earth-1)).
> **From 2026-08-22 `Earth` means this and only this: the permanent equal mint.**
>
> **Why `Earth`: the ground is the same beneath every city.** It completes the four
> elements — `Air`, `Earth`, `Water`, `Fire` — with no fifth left over, which is the
> reason the founder replaced `Sun`.
>
> 📐 **The metaphor's edge, stated where the metaphor is** *(the rule this corpus
> learned the hard way)*: **`Earth` is what the ground GIVES, never what it takes
> back.** A mechanism that reclaims from a city is not `Earth` — that was tried under
> this exact name and removed ([EARTH-1](rejected-ideas.md#earth-1)). ⚠️ **And `Earth`
> here never means the planet**, which this corpus also says often (*"every place on
> Earth is valued the same"*). ⚠️ *(Until 2026-08-22 this read
> "the only thing that adds energy"; [`Fire`](Fire-as-a-mechanism-for-Foundation.md)
> is a second minted stream, flowing the other way — to the Foundation and on to
> miners. **Earth remains the only minted stream that reaches cities.**)* Every other
> mechanism in AGC moves value that already exists — demurrage moves it from holders
> to their own city, [Air](Air-as-a-mechanism.md) moves a hoarded surplus back to
> miners, [Water](Water-as-a-mechanism.md) rains miner demurrage back on the cities.
> **Earth creates.** It is new supply arriving from outside the closed loop, and it
> arrives **the same everywhere** — the sun does not shine more on a wealthy district
> than a poor one, and neither does this. *(That refusal to rank is not decoration;
> it is §4 of this document and the reason the mechanism costs what it costs.)*
>
> ⚠️ **`X` remains the symbol for the amount.** `Earth` names the mechanism; `X` names
> the 157,680,000/yr it mints. This mirrors [Air](Air-as-a-mechanism.md), where the
> mechanism is `Air` and its rate is `DRAIN_NUM/DRAIN_DEN`. **No symbol was renamed
> by this document** — every formula reading `X` is unchanged.
>
> 🜁 **The elemental scheme.** AGC's mechanisms are being restructured onto **Air,
> Earth, Water, Fire, and Ether (Earth)**, on the principle that a currency whose
> premise is that held value decays should be named after the processes it imitates.
> Assigned so far: **Earth** (this document), **Air** (the drain), **Water**
> ([`Water-as-a-mechanism.md`](Water-as-a-mechanism.md), miner demurrage rained back
> on the whole roster — it held the name `Earth` briefly on 2026-08-22).
> ⬜ **`Earth` and `Fire` are named but attached to no mechanism — do not infer one.**

> **Scope:** the complete specification and reasoning for **Earth**, the permanent
> stream of new supply minted to **every roster city** in equal shares,
> unconditionally.
> **Status:** binding for the decision and the shape; ⚠️ **its three parameters are
> NOT settled and are genesis-frozen — see §8.** Resolves nothing on its own; the
> open half is **G3**.
> **Last updated:** 2026-08-22 *(named; mechanism unchanged since 2026-08-11, less
> `s`'s removal 2026-08-21)*
>
> 📄 **Authority note.** [`architecture.md`](architecture.md) §10.4 remains the
> longest-standing statement of this mechanism and its emission tables. This document
> consolidates it with the (now removed) qualification rules (§10.3), the
> equal-division principle
> ([`Purpose.md`](Purpose.md) §0–1) and the adversarial findings, which were spread
> across four files. ⬜ **Reducing §10.4 to a pointer is deliberately NOT done here** —
> commit `ada18c2` did exactly that refactor for Earth and silently deleted **15**
> §14 non-negotiables, nine of which were still missing nine days later. That
> consolidation is a separate, careful pass.

---


## 0A. 📌 CANONICAL — ✅ **`X` IS PER-CITY, NOT A POT TO DIVIDE.** Decided 2026-08-28 (founder)

> **Quote this block. Do not paraphrase it.** ⛔ **It supersedes every statement in this
> corpus that treats `X` as a fixed total divided by `N`.**

```
A city's Earth income is FIXED at 10,512 AGC/yr, forever, and does not depend on N.
Therefore  X_total = 10,512 × N,  and X grows when the roster grows.
```

**At genesis, `N = 15,000` gives `X_total = 157,680,000` — exactly one year of tail
emission.** ✅ ***The launch economics are unchanged. Only growth behaves differently.***

### 📐 Why — and it is not "everyone should get the same"

⛔ **Under division, admitting a new city DILUTES every existing one.**
[`Purpose.md`](Purpose.md) §0 says *every place on Earth is valued the same* — ⛔ **but
division gave every existing city a direct financial reason to keep new places out.**

> 📐 ***A currency whose stated principle is inclusion, and whose mechanics penalise it,
> will resolve that contradiction in favour of the mechanics.***

✅ **This removes it: admitting a city costs existing cities nothing.**

| `N` | ✅ **Per city (adopted)** | `X_total` | ⛔ Under division |
|---:|---:|---:|---:|
| **15,000** | **10,512** | **157,680,000** | 10,512 |
| 17,500 | **10,512** | 183,960,000 | ⛔ 9,010 *(−14%)* |
| 20,000 | **10,512** | 210,240,000 | ⛔ 7,884 *(−25%)* |
| 25,000 | **10,512** | 262,800,000 | ⛔ 6,307 *(−40%)* |

### ✅ And it improves the dilution attack

⛔ **Under division, inflating a town's population stole from all 15,000 cities.**
✅ **Now it only creates new money — nobody loses income.**
📐 ***The attack loses its victim class: it stops being theft and becomes mild inflation,
spread across all holders.***

### ⚠️ Three costs, stated at the same volume

1. ⛔ **`X` is no longer bounded by a constant — it is bounded by GEOGRAPHY.** *How many
   places on Earth have 40,000 people.* ✅ **Realistically ~25,000, so `X` caps near
   1.67× today's.** ⚠️ **Bounded, and it must be said that way, because
   [ARCH-6](rejected-ideas.md#arch-6) rejected unbounded emission.**
2. ⛔ **Miners are diluted.** At year 1000 with `N = 20,000`: **miners 50.8% → 44.0%**,
   Earth 46.2% → 53.4%. ⚠️ *Still "miners keep 100% of what they mine" — this mints
   alongside* — ⛔ **but `architecture.md` §10.4's claim that `X` *declines as a share of
   supply* is NO LONGER TRUE.**
3. 🔴 **`ROSTER_MIN_POPULATION` is economically load-bearing again.** ⛔ **G1 settled that
   it *"sizes the roster and gates nothing."* That is false as of today — it now controls
   the money supply.** ⛔ **G1 REOPENED.**

### ✅ The restated anchor, which is cleaner than the old one

> ⛔ ~~*"`X` equals one year of tail emission."*~~
> ✅ ***"A city's income is fixed at 10,512 AGC/yr — the figure a year of tail emission
> bought at genesis. The tail set the SCALE of a city's income, not the size of a pot to
> divide."***

📐 *That is probably what §10.4 meant all along; division was the implementation, not the
intent.*

⚠️ **Corpus-wide consequence:** every absolute figure for `X` in this repository —
`157,680,000/yr`, `157.68B by year 1000` — is now **"at `N` = 15,000"**, not a constant.

---

## 0. The decision

**Each year the protocol mints an amount `X` equal in value to tail emission and
divides it equally among **every city on the roster** — no qualification of any kind.
Miners keep 100% of the block reward — Earth redirects nothing and costs them nothing. It is permanent from day
one, and it does not taper, compound, or end.**

| | |
|---|---|
| Amount | **`X` = 157,680,000 AGC/yr** — equal to one year of tail emission *(600 AGC/block × 262,800 blocks/yr; own derivation, matches §10.4's tables)* |
| Split | **equally among all ~15,000 roster cities** — `157,680,000 ÷ 15,000` = **10,512 AGC/city/yr**, a constant |
| Source | **newly minted, alongside the block reward** — not carved out of it |
| Qualification | ⛔ **NONE — removed 2026-08-22.** Every roster city receives, unconditionally (§2) |
| Where a dormant city's share goes | ✅ **to the city, and it stays there.** ⛔ **Nothing reclaims it — no ceiling, no floor, no clawback** (§2.2). It accumulates until that city can spend it |
| Supply effect | ⚠️ **increase — Earth is one of AGC's two supply-creating mechanisms.** The other is [`Fire`](Fire-as-a-mechanism-for-Foundation.md), which mints to the Foundation and whose residue reaches **miners** — **the opposite direction to Earth's** |
| Duration | **permanent and flat.** Year one and year five hundred pay the same |
| Decided | 2026-08-11 (`architecture.md` §10.4). Became the *sole* city stream 2026-08-21 when `s` was removed (§10.3) |

---

## 1. What Earth is not

| | |
|---|---|
| A bootstrap | ❌ **no.** §10.4 is explicit: a permanent stream, not a bootstrapping mechanism. A city receives the same amount forever, so there is no taper to explain |
| Carved from miners | ❌ **no.** Minted *alongside* the block reward. `s` — the removed subsidy — was the one flow that reduced miner reward; Earth never did |
| Proportional to anything | ❌ **no.** Not to population, wealth, GDP, throughput, or activity level. A village receives exactly what a megacity receives |
| Gated on anything at all | ❌ **no, as of 2026-08-22.** Population does not gate it, activity does not gate it, treasury size does not gate it. See §2 |
| Payable to a person | ❌ **no.** It lands in a keyless city treasury, and leaving it requires §7.7's release quorum |

---

## 2. There is no qualification — and removing it dissolved an attack

**Decided 2026-08-22 (founder): `SUBSIDY_MIN_INFLOW` and `SUBSIDY_CAP` are removed from
AGC entirely.** Earth mints to **every city on the roster**, always, with no test of
activity, treasury size, or anything else. **A city receives because it is on the
roster.**

> 🜃 **The reasoning matches the name.** The ground does not check whether a place has
> been productive; it is simply there, the same, under all of them. Together with
> [`Water`](Water-as-a-mechanism.md) — *"rain happens everywhere"* — both protocol
> streams to cities are now unconditional. **Land and rain arrive without being
> earned, and only what a city *does* with them is earned.**

### 2.1 The attack did not get harder — it stopped existing

The dilution attack (§5) worked by an attacker activating dormant roster cities to
inflate `N`, thinning every honest city's share. **With no qualification there is
nothing to activate.** `N` is pinned to the roster:

| | Honest city's share |
|---|---|
| Old, gated, ~100 qualifying | 1,576,800 AGC/yr |
| Old, gated, attacker inflates to 15,000 | 10,512 AGC/yr — **a 99.3% cut** |
| **Now, ungated** | **10,512 AGC/yr — and no actor can change it** |

**`N` is a constant, not a variable an attacker shares control of.** Cities cannot be
fabricated: the roster is a fixed canonical list of ~15,000 places compiled at
`ROSTER_MIN_POPULATION` = 40,000 (`architecture.md` §6). **A structural impossibility
replaces a parameter that had to be tuned to make an attack expensive** — and
adversarial review had already found that parameter ineffective (§5).

> 📐 **What was actually given up: the early-qualifier windfall.** Under gating, a
> city in a small qualifying set drew up to 1,576,800/yr; now every city draws 10,512
> forever. **The old upside was never a design goal — it was an artefact of few cities
> having organised yet**, and it is the same year-of-founding advantage `architecture.md`
> §13 Q9 Departure 3 has to disclose. Removing it makes the stream flat in *both*
> directions: same amount every year, same amount for every city.

### 2.2 ✅ Nothing conditions Earth, and nothing takes it back

⛔ **`Purpose.md` §4.1 was RETIRED on 2026-08-22.** It was the last condition on
receiving Earth, and while it stood **§0's word "unconditionally" was false**: a city that
had never paid anyone had its share minted to miners instead.

✅ **It is true now.** **Every roster city receives 10,512 AGC/yr, always, with no test
of any kind** — no qualification, no activity, no quorum, no proxy for one.

> ⛔ **AGC tried twice to solve the dormant-city problem and removed both attempts.**
>
> | Attempt | Fate |
> |---|---|
> | **`Purpose.md` §4.1** — withhold the mint until the city has spent | ⛔ **Retired 2026-08-22.** It made Earth do two jobs and **starved every city at launch** — at genesis nobody has paid anyone, so 100% of Earth minted to miners |
> | **`Earth`** — mint it, then reclaim above a 3-year floor | ⛔ **Removed 2026-08-22** ([`rejected-ideas.md` EARTH-1](rejected-ideas.md#earth-1)). Four adversarial findings on first review, and it **took money from cities that had not organised yet** |
>
> ✅ **The decision now is that there is no mechanism.** *(founder, 2026-08-22.)* **A
> dormant city's share accumulates in its own treasury, indefinitely, and it is
> theirs.** ⚠️ **The accepted cost is recorded in Earth's header** — at 14,000 dormant
> cities that is 4.4B AGC frozen by year 30, ~47% of new supply long-run. **Not
> destroyed; waiting.** §7.7's recruitment argument runs on exactly that balance.

**How the two differ — and why one was removed while the other became `Earth`:**

⛔ **Earth must never acquire a condition again, and must never be paired with a
mechanism that takes back what it minted.** Both were tried on 2026-08-22 and both were
removed the same day. **A city's share is its own the moment it is minted.**

📐 **The lesson those two attempts bought:** *every attempt to solve the dormant-city
problem inside the mint made something worse.* **The problem is [G13's](roadmap.md) —
value reaching cities that cannot spend it — and it must be solved there or accepted,
not smuggled into Earth.*

### 2.3 ⚠️ `ROSTER_MIN_POPULATION` is still not a gate — it is the roster

`ROSTER_MIN_POPULATION` = 40,000 sizes the **roster** — which places exist on the chain at
all, ~15,000 of them — and gates nothing downstream. [`city-treasury.md`](city-treasury.md)
§2 records that treating it as a gate produced a documented bug — the crate's own
comment used to describe it as *"minimum population for a city to host its own
treasury."* ✅ **Both the comment and the name were fixed on 2026-08-22**; the constant
is now `ROSTER_MIN_POPULATION`.

⚠️ **Now that qualification is gone, the roster is the *only* thing determining who
receives Earth** — far more load-bearing than when it was one condition among three.

✅ **Which is why the floor is now FIXED and tracked (founder, 2026-08-22).**
**`ROSTER_MIN_POPULATION` = 40,000 is a hard number**, on [`roadmap.md`](roadmap.md) §4's
**genesis freeze list under G3**, alongside `EMISSION_SPEED_FACTOR_PER_MINUTE`. It is
correct in code today — `ROSTER_MIN_POPULATION` in
`reference/city-dataset/src/routing.rs`.

> ⚠️ **Freezing the threshold is necessary and NOT sufficient — this is the part that
> is easy to miss.** `N` is set by the threshold **and the dataset together.** Two
> cities added to the roster later changes `N` to 15,002 and changes **every** city's
> income, because the income *is* `X ÷ N`. **What must be frozen is the compiled
> roster, not just the number that compiles it.** ⬜ The real roster does not exist yet
> — R2 still ships a 15-city sample — so this freeze happens in the genesis pass or not
> at all.

---

## 3. The numbers

**Per city, per year, forever.** Since 2026-08-22 there is only one number, because
`N` is the roster and the roster is fixed:

> ### 🜃 **10,512 AGC per city per year** — `157,680,000 ÷ 15,000`
> Every roster city. Every year. Year one and year five hundred. **No condition, no
> variation, nothing any actor can change.**

⚠️ **The table below is now HISTORICAL** — it showed how the per-city figure moved
with the size of the qualifying set, and there is no longer a qualifying set. It is
kept because ~~`N`~~-dependent figures are cited across the corpus and a reader needs
to know where they came from:

| ~~Qualifying cities~~ *(historical)* | ~~`X` per city/yr~~ |
|---|---|
| ~~100~~ | ~~1,576,800~~ |
| ~~1,000~~ | ~~157,680~~ |
| ~~10,000~~ | ~~15,768~~ |
| **15,000** *(the roster — now the only case)* | **10,512** ✅ |

> ⚠️ **Consequence for every other document.** Figures published "at 1,000 qualifying
> cities" — `Purpose.md` §1 and §2, `city-treasury.md` §3, `architecture.md` §10.4,
> `rejected-ideas.md` ARCH-7 — were computed against a variable that no longer varies.
> **The live figure is always the 15,000-city row.** ⬜ Re-deriving each of those
> tables against a fixed `N` is owed and is NOT done here.

**Against emission** — Earth is a fixed absolute amount, so it declines as a share of
supply rather than compounding *(§10.4's table, factor 21)*:

| Year | Miner emission | `X` | `X` as % of supply | `X` as % of miner income |
|---|---|---|---|---|
| 1 | 4,089,391,979 | 157,680,000 | 3.71% | 3.86% |
| 5 | 1,500,642,544 | 157,680,000 | 9.51% | 10.51% |
| 9 | 550,675,518 | 157,680,000 | 22.26% | 28.64% |
| **15** | 157,680,000 | 157,680,000 | **50.00%** | **100%** |
| 100 | 157,680,000 | 157,680,000 | 50.00% | 100% |

**From year 15 the rule states in one sentence: cities collectively receive what
miners receive.** That is the year main emission is exhausted and only tail emission
remains — `EMISSION_SPEED_FACTOR_PER_MINUTE` = 21 was chosen to land it there
(§10.5).

---

## 4. Why equal, and what it refuses

From [`Purpose.md`](Purpose.md) §0, which is the reasoning this mechanism exists to
serve:

> A protocol that pays cities in proportion to their economic throughput has decided
> that a wealthy district is worth more than a poor one, and that a large city is
> worth more than a small one. It would be reproducing, in consensus code, exactly
> the concentration that makes the money supply useless to most places. **AGC
> declines to hold that opinion.**

The chain cannot see wealth, population, GDP, or importance — **and it must not
acquire the ability to.** What it can see is whether a city is *active*. That is a
**threshold, not a ranking**: a city is either participating or it is not, and every
participating city is worth the same.

Paired with [`city-treasury.md`](city-treasury.md) §0's invariant, the two halves
read: **what you raise is yours, and what the protocol creates is shared in equal
parts.**

---

## 5. ⛔ The dilution attack — DISSOLVED 2026-08-22, kept as the record

> ⛔ **This attack no longer exists.** It is retained per `architecture.md` §14's rule,
> because the reasoning is what justifies the removal and must not be re-proposed
> without it. **What killed it was deleting the gate, not tuning it.**

**How it worked.** The pool is fixed, so an attacker who got junk cities into the
split stole nothing — they **thinned everyone's share**:

| Honest cities | Junk cities in the split | Honest city received |
|---|---|---|
| 100 | 0 | 100% |
| 100 | 900 | 10% |
| 100 | 9,900 | **1%** |

**Why it is gone.** Every roster city is in the split already. There is no admission
to buy, so `N` cannot be moved (§2.1). ✅ **An honest city's 10,512/yr is now
un-thinnable by any actor at any cost.**

### 5.1 The defence table, and why removing a defence made things safer

Four defences were named. **Only three were consensus, and adversarial review had
already broken one of the three:**

| # | Defence | Was enforced by | Fate |
|---|---|---|---|
| 1 | `SUBSIDY_MIN_INFLOW` above dust | consensus | ⛔ **removed** — it defended a hole that no longer exists |
| 2 | Recent-period eligibility | consensus | 🔴 **was already broken** — see below |
| 3 | `k_in` deposits before a city publishes | consensus | ✅ **unaffected**, still live for its own purposes |
| 4 | Release quorum (20 members) | ⚠️ **the platform**, not consensus | ✅ unaffected; still policy, not protocol |

> 🔴 **Defence 2 never held** *(adversarial review 2026-08-15, [`Purpose.md`](Purpose.md) §4).*
> The argument was that recent-period eligibility turns a one-time purchase into a
> subscription. **It does not: the demurrage the attacker pays lands in the treasury
> of the city they are farming, so it never leaves them. A deposit, not a cost.**
>
> **This is why removing the gate loses nothing.** Defence 1 was being asked to carry
> the whole load precisely because defence 2 had collapsed — and defence 1 was an
> unsized, genesis-frozen constant nobody could calibrate, because Jean's finding
> meant it had to be sized against a payoff where the attacker's cost is
> *recoverable*. **AGC has traded an un-sizeable parameter for a structural
> impossibility.**

### 5.2 What still defends the harvest attack — and it is not in this section

Jean's *other* finding — **qualify a dormant city, let a share pile up for years, seat
a sockpuppet quorum once, harvest** — ⛔ **is neither defeated nor bounded. It is
accepted.**

Both mechanisms that addressed it were removed on 2026-08-22 (§2.2), so **a dormant
city's pile grows at 10,512/yr without limit** and patience pays. ⚠️ **What stands
against it is the social layer, not consensus**: extraction still needs §7.7's twenty
tenured members and **G16-eligible verifiers drawn from established members**. ⬜ **G16
is open**, and this attack is now one of the things it carries.

---

## 6. Consensus notes

- ⚠️ **`X` is minted alongside emission and is NOT part of `already_generated_coins`**
  (`architecture.md` §15, Integer Width Policy). That field is what §10.0's reward curve is computed *from*;
  adding `X` to it would feed the mint back into the emission formula.
- **Consequence, stated plainly:** the coins in existence outrun the `MONEY_SUPPLY`
  ceiling roughly **five years earlier** than the main curve alone would. This is
  expected and recorded, not an error — see `architecture.md` §15 on why the
  `already_generated_coins` field must **not** be widened.
- **Supply comes from three sources: miner emission, Earth, and
  [`Fire`](Fire-as-a-mechanism-for-Foundation.md)** *(⚠️ was "two sources only" until
  Fire was accepted 2026-08-22)*. Since `s`'s removal there is no redirect to except.

---

## 7. How Earth sits against the other elements

| | Direction | Creates supply? | Gate |
|---|---|---|---|
| **🜃 Earth** *(this document)* | protocol → cities | ⚠️ **yes — one of two** | ⛔ **none** — all roster cities (§2) |
| **🜂 [Fire](Fire-as-a-mechanism-for-Foundation.md)** | protocol → Foundation → **miners** | ⚠️ **yes — the other** | keyholder spend; residue decays |
| **🜁 [Air](Air-as-a-mechanism.md)** | cities → miners | no | has spent, and holds > 5× income |
| **🜄 [Water](Water-as-a-mechanism.md)** | miners → cities | no | ⬜ not designed; pays **all roster cities**, no qualification test |
| ~~🜃 Earth~~ | ~~cities → miners~~ | — | ⛔ **REMOVED 2026-08-22** — [`rejected-ideas.md` EARTH-1](rejected-ideas.md#earth-1) |

> ✅ **Earth and Water are now symmetric — the asymmetry this box used to explain is
> gone.** It argued that Earth could afford to be selective because it mints into a
> *fixed* pool, while Water could not because its pool is *variable*. **On 2026-08-22
> Earth's qualification was removed as well**, and the argument turned out to point the
> other way: a fixed pool is exactly what makes selection *dangerous*, because
> admitting cities thins everyone (§5).
>
> **Both streams now reach the same ~15,000 roster cities unconditionally.** Ground
> and rain, neither of which checks who has been productive. *Only what a city does
> with them is earned.*

⛔ **Earth and Air are not opposites and must not be netted.** Earth mints to **every
roster city** equally; Air drains *one* hoarding city to miners. A city can be
receiving Earth and paying Air in the same period, and that is not a contradiction —
**every** city receives Earth, and this one also happens to be sitting on more than five
years of income.

---

## 8. Open items — ⛔ most of G3's Earth parameters no longer exist

✅ **Removed 2026-08-22, and with them the risk of freezing them wrong.** `roadmap.md`
§4 freezes G3 at genesis, so a bad value could not have been corrected without a hard
fork. **`SUBSIDY_MIN_INFLOW`, `SUBSIDY_CAP` and the "recent period" length are gone —
three unsized genesis-frozen constants deleted rather than guessed.** That is the
practical case for this change, alongside §2.1's.

| Was open under G3 | Now |
|---|---|
| ~~`SUBSIDY_MIN_INFLOW` sizing~~ | ⛔ **moot — constant removed** |
| ~~`SUBSIDY_CAP` sizing, and whether a cap suits a permanent stream~~ | ⛔ **moot — constant removed** |
| ~~The "recent period" length~~ | ⛔ **moot — no recent-period test** |
| ~~Rename both, since they gate Earth and not a subsidy~~ | ⛔ **moot — nothing to rename** |

**What is still open:**

1. ✅ **`ROSTER_MIN_POPULATION` — CLOSED 2026-08-22.** Fixed at **40,000, a hard number**,
   and now tracked under **G3** on §4's genesis freeze list (§2.3). It was the
   parameter risk that replaced the two removed ones, and it is no longer untracked.
   ⬜ **What remains is not the number but the list:** the compiled roster must be
   frozen with it, and it does not exist yet (R2 ships a 15-city sample).
2. ⬜ **Re-derive the per-city tables against a fixed `N`.** Several documents publish
   figures "at 1,000 qualifying cities" against a variable that no longer varies (§3).
3. ⬜ **G13 is unchanged and unmitigated.** Value reaches cities below quorum that
   cannot spend it, and **nothing reclaims it** — both attempts were removed 2026-08-22
   (§2.2). ⚠️ *That was always G13's problem rather than Earth's, and it is now visibly
   so.* **Whether §7.7's quorum should gate release rather than receipt is
   G13's open shape**, shared with [`Water`](Water-as-a-mechanism.md) §2.1.

---

## 9. Non-negotiables

⬜ **Earth never ranks cities.** No proportionality to population, wealth, throughput
or importance may be introduced. **There is no qualification at all**, and the split
is equal.

⬜ **Earth never reduces the block reward.** It is minted alongside. Miners keep 100%
of what they mine (`architecture.md` §10.3).

⬜ **`X` must never enter `already_generated_coins`.**

⬜ **Nothing may be added that reads more than already-published data.** No
attestation, no membership signal, no new trusted input. *(With qualification removed
there is nothing left to read at all — keep it that way.)*

⛔ **A city's share is its own, and nothing takes it back.** Earth must never withhold
from a city that has not organised (§4.1's error) **and must never be paired with a
mechanism that reclaims what it minted** (Earth's). *Both were tried and both were
removed on 2026-08-22 — §2.2.* **The dormant-city problem belongs to G13.**

⬜ **`N` must stay a constant.** The moment any rule can add or remove cities from the
split, the dilution attack of §5 returns.

> ✅ **RESOLVED 2026-08-22 — [`Fire`](Fire-as-a-mechanism-for-Foundation.md) was
> accepted, and this document no longer claims to be the only supply-creating
> mechanism.** **AGC now has two: Earth and Fire — and they flow in opposite
> directions.** Earth mints **to cities**, unconditionally and equally. Fire mints **to
> the Foundation**, whose unused balance decays **to miners**. *Corrected in §0, §7 and
> the non-negotiables below.*
